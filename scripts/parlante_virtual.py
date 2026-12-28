#!/usr/bin/env python3
"""Un chip de Bluetooth y un parlante, los dos simulados, para probar el Bluetooth de Óxido OS
sin radio ni tablet.

El parlante es de Bumble (https://github.com/google/bumble), una pila de Bluetooth hecha por otros:
si Óxido OS se entiende con ella, no es solo porque los dos lados tengan el mismo error. Al chip
simulado de Bumble le faltan partes (buscar, cifrar, volver con una clave guardada): van aquí.

    python3 -m venv entorno && entorno/bin/pip install bumble
    entorno/bin/python scripts/parlante_virtual.py --puerto 9000 --sonido oido.sbc

Óxido OS se le conecta con OXIDO_CHIP=tcp:127.0.0.1:9000 (las pruebas `otra_pila_…`), o en el
emulador con PARLANTE=1. Lo que llega queda en el archivo, en SBC: `ffmpeg -i oido.sbc oido.wav`.

Mientras corre, acepta órdenes por la entrada: «boton siguiente», «volumen 80» (de 0 a 127, como si
lo cambiaran con sus botones), «irse», «volver», «olvidar» (borra la clave, como un parlante que se
restableció).
"""
import argparse
import asyncio
import logging
import sys

from bumble import a2dp, avc, avdtp, avrcp, hci, l2cap
from bumble.controller import Controller
from bumble.core import PhysicalTransport
from bumble.device import Device, DeviceConfiguration
from bumble.host import Host
from bumble.link import LocalLink
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport import open_transport

BIEN = hci.HCI_ErrorCode.SUCCESS
EN_CURSO = hci.HCI_COMMAND_STATUS_PENDING


def decir(*partes):
    print(*partes, flush=True)


class Chip(Controller):
    """El chip simulado, con lo que al de Bumble le falta para Bluetooth clásico."""

    # Como el de la tablet: paquetes de 1021 bytes, y pocos a la vez.
    acl_data_packet_length = 1021
    total_num_acl_data_packets = 8
    clase = 0
    escucha = 0
    largo_de_la_clave = 16

    def on_hci_write_class_of_device_command(self, command):
        self.clase = command.class_of_device
        return super().on_hci_write_class_of_device_command(command)

    def on_hci_write_scan_enable_command(self, command):
        self.escucha = command.scan_enable
        return super().on_hci_write_scan_enable_command(command)

    def _bien(self, _command):
        return hci.HCI_StatusReturnParameters(BIEN)

    on_hci_write_default_link_policy_settings_command = _bien
    on_hci_write_inquiry_mode_command = _bien
    on_hci_write_page_timeout_command = _bien

    # Buscar: contestan los que se dejan ver.
    def on_hci_inquiry_command(self, command):
        self._send_hci_command_status(EN_CURSO, command.op_code)
        lazo = asyncio.get_running_loop()
        for c in self.link.controllers:
            if c is not self and getattr(c, "escucha", 0) & 1:
                nombre = c.local_name.encode()
                presentacion = bytes([len(nombre) + 1, 9]) + nombre
                self.send_hci_packet(
                    hci.HCI_Extended_Inquiry_Result_Event(
                        num_responses=1,
                        bd_addr=c.public_address,
                        page_scan_repetition_mode=1,
                        reserved=0,
                        class_of_device=c.clase,
                        clock_offset=0x1234,
                        rssi=-50,
                        extended_inquiry_response=presentacion.ljust(240, b"\0"),
                    )
                )
        self.fin_de_busqueda = lazo.call_later(
            1.0, lambda: self.send_hci_packet(hci.HCI_Inquiry_Complete_Event(status=BIEN))
        )

    def on_hci_inquiry_cancel_command(self, _command):
        self.fin_de_busqueda.cancel()
        return hci.HCI_StatusReturnParameters(BIEN)

    # Llamar a quien no está, o no escucha: nadie contesta.
    def on_hci_create_connection_command(self, command):
        otro = self.link.find_classic_controller(command.bd_addr)
        if otro is None or not otro.escucha & 2:
            self._send_hci_command_status(EN_CURSO, command.op_code)
            asyncio.get_running_loop().call_later(
                1.0,
                lambda: self.on_classic_connection_complete(command.bd_addr, hci.HCI_ErrorCode.PAGE_TIMEOUT_ERROR),
            )
            return
        super().on_hci_create_connection_command(command)

    def on_hci_reject_connection_request_command(self, command):
        self._send_hci_command_status(EN_CURSO, command.op_code)
        self.classic_connections.pop(command.bd_addr, None)
        decir(f"chip: se rechazó una llamada (0x{command.reason:02x})")
        otro = self.link.find_classic_controller(command.bd_addr)
        otro.classic_connections.pop(self.public_address, None)
        otro.on_classic_connection_complete(self.public_address, command.reason)

    # Autenticar: primero se pregunta por la clave guardada; las dos tienen que ser la misma.
    def on_hci_authentication_requested_command(self, command):
        c = self.find_classic_connection_by_handle(command.connection_handle)
        self._send_hci_command_status(EN_CURSO, command.op_code)
        # Si el otro ya partió, este choca con él: así avisa un chip de verdad.
        if getattr(self._otra(c)[1], "pide_autenticar", False):
            decir("chip: los dos quisieron autenticar a la vez")
            self._autenticado(c, hci.HCI_ErrorCode.LMP_ERROR_TRANSACTION_COLLISION_OR_LL_PROCEDURE_COLLISION_ERROR)
            return
        c.pide_autenticar = True
        self.send_hci_packet(hci.HCI_Link_Key_Request_Event(bd_addr=c.peer_address))

    def _otra(self, c):
        otro = self.link.find_classic_controller(c.peer_address)
        return otro, otro.classic_connections[self.public_address]

    def _autenticado(self, c, estado):
        self.send_hci_packet(hci.HCI_Authentication_Complete_Event(status=estado, connection_handle=c.handle))

    def on_hci_link_key_request_reply_command(self, command):
        c = self.classic_connections[command.bd_addr]
        c.ssp_state.link_key = command.link_key
        otro, oc = self._otra(c)
        if getattr(c, "pide_autenticar", False):
            otro.classic_connections[self.public_address].ssp_state.link_key = None
            otro.send_hci_packet(hci.HCI_Link_Key_Request_Event(bd_addr=self.public_address))
        else:
            igual = oc.ssp_state.link_key == command.link_key
            oc.ssp_state.authenticated = c.ssp_state.authenticated = igual
            oc.pide_autenticar = False
            otro._autenticado(oc, BIEN if igual else hci.HCI_ErrorCode.AUTHENTICATION_FAILURE_ERROR)
        return hci.HCI_StatusAndAddressReturnParameters(status=BIEN, bd_addr=command.bd_addr)

    def on_hci_link_key_request_negative_reply_command(self, command):
        c = self.classic_connections[command.bd_addr]
        if getattr(c, "pide_autenticar", False):
            c.pide_autenticar = False
            return super().on_hci_link_key_request_negative_reply_command(command)
        otro, oc = self._otra(c)
        oc.pide_autenticar = False
        otro._autenticado(oc, hci.HCI_ErrorCode.PIN_OR_KEY_MISSING_ERROR)
        return hci.HCI_StatusAndAddressReturnParameters(status=BIEN, bd_addr=command.bd_addr)

    # Cifrar: solo si ya se autenticaron.
    def on_hci_set_connection_encryption_command(self, command):
        self._send_hci_command_status(EN_CURSO, command.op_code)
        c = self.find_classic_connection_by_handle(command.connection_handle)
        otro, oc = self._otra(c)
        for chip, con in ((self, c), (otro, oc)):
            bien = c.ssp_state.authenticated
            chip.send_hci_packet(
                hci.HCI_Encryption_Change_Event(
                    status=BIEN if bien else hci.HCI_ErrorCode.INSUFFICIENT_SECURITY_ERROR,
                    connection_handle=con.handle,
                    encryption_enabled=int(bien),
                )
            )

    def on_hci_read_encryption_key_size_command(self, command):
        return hci.HCI_Read_Encryption_Key_Size_ReturnParameters(
            status=BIEN, connection_handle=command.connection_handle, key_size=self.largo_de_la_clave
        )


class Oido(avrcp.Delegate):
    """El control remoto del parlante, que deja manejar su volumen desde afuera."""

    def __init__(self):
        super().__init__([avrcp.EventId.VOLUME_CHANGED])
        self.volume = 40

    async def set_absolute_volume(self, volume):
        self.volume = volume
        decir(f"parlante: le fijaron el volumen en {volume}")


class Parlante:
    BOTONES = {
        "tocar": avc.PassThroughFrame.OperationId.PLAY,
        "pausar": avc.PassThroughFrame.OperationId.PAUSE,
        "siguiente": avc.PassThroughFrame.OperationId.FORWARD,
        "anterior": avc.PassThroughFrame.OperationId.BACKWARD,
        "subir": avc.PassThroughFrame.OperationId.VOLUME_UP,
        "bajar": avc.PassThroughFrame.OperationId.VOLUME_DOWN,
    }

    def __init__(self, enlace, direccion, archivo, capacidad, largo_de_la_clave):
        self.chip = Chip("parlante", link=enlace, public_address=hci.Address(direccion, hci.AddressType.PUBLIC_DEVICE))
        self.chip.largo_de_la_clave = largo_de_la_clave
        self.archivo = open(archivo, "wb") if archivo else None
        config = DeviceConfiguration()
        config.name = "Parlante de prueba"
        config.class_of_device = 0x240414
        config.classic_enabled = True
        config.le_enabled = False
        config.keystore = None
        config.address = hci.Address(direccion, hci.AddressType.PUBLIC_DEVICE)
        self.equipo = Device(config=config, host=Host(self.chip, self.chip))
        self.equipo.sdp_service_records = {0x10001: a2dp.make_audio_sink_service_sdp_records(0x10001)}
        self.equipo.pairing_config_factory = lambda _c: PairingConfig(
            mitm=capacidad != PairingDelegate.IoCapability.NO_OUTPUT_NO_INPUT, delegate=PairingDelegate(capacidad)
        )
        self.paquetes = self.bytes = 0
        self.ultimo = None
        self.conexion = None

    async def empezar(self):
        await self.equipo.power_on()
        self.equipo.on("connection", self.al_conectar)
        self.oyente = avdtp.Listener.for_device(self.equipo)
        self.oyente.on("connection", self.al_hablar)
        self.oido = Oido()
        self.mando = avrcp.Protocol(self.oido)
        self.mando.listen(self.equipo)
        self.mando.on("connection", lambda: asyncio.ensure_future(self.escuchar_estado()))
        await self.equipo.set_discoverable(True)
        await self.equipo.set_connectable(True)

    def al_conectar(self, conexion):
        self.conexion = conexion
        self.ultimo = None
        decir("parlante: conectado")
        conexion.on("disconnection", lambda r: decir(f"parlante: desconectado (0x{r:02x})"))

    async def escuchar_estado(self):
        decir("parlante: control remoto conectado")
        # (Avisa cuando el canal recién se pide: falta que termine de abrirse.)
        await asyncio.sleep(0.5)
        try:
            eventos = await self.mando.get_supported_events()
            decir("parlante: avisos que ofrece:", [int(e) for e in eventos])
            decir("parlante: estado:", (await self.mando.get_play_status()).play_status.name)
            async for estado in self.mando.monitor_playback_status():
                decir("parlante: estado:", estado.name)
        except Exception as e:
            decir("parlante: control remoto terminado:", type(e).__name__, e)

    def al_hablar(self, protocolo):
        S = a2dp.SbcMediaCodecInformation
        capacidades = avdtp.MediaCodecCapabilities(
            media_type=avdtp.AVDTP_AUDIO_MEDIA_TYPE,
            media_codec_type=a2dp.A2DP_SBC_CODEC_TYPE,
            media_codec_information=S(
                sampling_frequency=S.SamplingFrequency.SF_44100 | S.SamplingFrequency.SF_48000,
                channel_mode=S.ChannelMode.MONO | S.ChannelMode.DUAL_CHANNEL | S.ChannelMode.STEREO | S.ChannelMode.JOINT_STEREO,
                block_length=S.BlockLength.BL_4 | S.BlockLength.BL_8 | S.BlockLength.BL_12 | S.BlockLength.BL_16,
                subbands=S.Subbands.S_4 | S.Subbands.S_8,
                allocation_method=S.AllocationMethod.LOUDNESS | S.AllocationMethod.SNR,
                minimum_bitpool_value=2,
                maximum_bitpool_value=53,
            ),
        )
        salida = protocolo.add_sink(capacidades)
        salida.on("configuration", lambda: decir("parlante: acordado", salida.configuration))
        salida.on("start", lambda: decir("parlante: suena"))
        salida.on("suspend", lambda: decir("parlante: en pausa"))
        salida.on("rtp_packet", self.al_sonar)
        salida.on("rtp_channel_close", lambda: decir("parlante: canal de música cerrado"))

    def al_sonar(self, paquete):
        if self.ultimo is not None and paquete.sequence_number != (self.ultimo + 1) & 0xFFFF:
            decir("parlante: SE PERDIÓ UN PAQUETE")
        self.ultimo = paquete.sequence_number
        self.paquetes += 1
        self.bytes += len(paquete.payload)
        if self.archivo:
            self.archivo.write(paquete.payload[1:])
            self.archivo.flush()

    async def volver(self, a):
        """El parlante se enciende y llama él, como hacen casi todos."""
        c = await self.equipo.connect(a, transport=PhysicalTransport.BR_EDR)
        await c.authenticate()
        await c.encrypt()
        decir("parlante: volvió por su cuenta y cifró")

    async def orden(self, texto, a):
        que, _, resto = texto.partition(" ")
        if que == "boton":
            await self.mando.send_key_event(self.BOTONES[resto], True)
            await self.mando.send_key_event(self.BOTONES[resto], False)
        elif que == "volumen":
            self.oido.volume = int(resto)
            self.mando.notify_volume_changed(int(resto))
        elif que == "irse":
            await self.conexion.disconnect()
        elif que == "volver":
            await self.volver(a)
        elif que == "olvidar":
            await self.equipo.keystore.delete_all()
        elif que == "cuenta":
            pass
        decir(f"hecho: {texto} · {self.paquetes} paquetes, {self.bytes} bytes")


async def principal():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--puerto", type=int, default=9000)
    p.add_argument("--conectarse", metavar="PUERTO", type=int, help="en vez de esperar, conectarse a ese puerto (el emulador)")
    p.add_argument("--sonido", help="archivo donde dejar lo que suena, en SBC")
    p.add_argument("--con-pantalla", action="store_true", help="un aparato que muestra un número y pide compararlo")
    p.add_argument("--clave-corta", action="store_true", help="un parlante que ofrece una clave de cifrado de 1 byte")
    p.add_argument("--detalle", action="store_true")
    a = p.parse_args()
    logging.basicConfig(level=logging.DEBUG if a.detalle else logging.ERROR)
    enlace = LocalLink()
    via = f"tcp-client:127.0.0.1:{a.conectarse}" if a.conectarse else f"tcp-server:127.0.0.1:{a.puerto}"
    async with await open_transport(via) as (origen, destino):
        propia = hci.Address("C0:DE:00:00:00:01", hci.AddressType.PUBLIC_DEVICE)
        chip = Chip("oxido", host_source=origen, host_sink=destino, link=enlace, public_address=propia)
        chip.largo_de_la_clave = 1 if a.clave_corta else 16
        capacidad = PairingDelegate.IoCapability.DISPLAY_OUTPUT_AND_YES_NO_INPUT if a.con_pantalla else PairingDelegate.IoCapability.NO_OUTPUT_NO_INPUT
        parlante = Parlante(enlace, "C0:DE:00:00:00:02", a.sonido, capacidad, chip.largo_de_la_clave)
        await parlante.empezar()
        decir("listo")
        entrada = asyncio.StreamReader()
        await asyncio.get_running_loop().connect_read_pipe(lambda: asyncio.StreamReaderProtocol(entrada), sys.stdin)
        while linea := await entrada.readline():
            try:
                await parlante.orden(linea.decode().strip(), propia)
            except Exception as e:
                decir(f"falló: {linea.decode().strip()}: {type(e).__name__} {e}")
        await asyncio.sleep(0)


if __name__ == "__main__":
    asyncio.run(principal())
