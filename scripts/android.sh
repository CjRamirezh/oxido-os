#!/usr/bin/env bash
# Compila Óxido OS para Android/LineageOS y arma el APK (sin Gradle).
#
#   scripts/android.sh            compila y deja dist/oxido-os.apk
#   scripts/android.sh instalar   además lo instala y lo abre en la tablet conectada por adb
#
# La arquitectura sale del perfil del equipo (equipos/): la SM-T510 con LineageOS usa un
# sistema de 32 bits (armeabi-v7a). Otro equipo: EQUIPO=mi-equipo scripts/android.sh
# A mano, por ejemplo para un emulador de PC: ABI=x86_64 scripts/android.sh
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/comun.sh

SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
PLATFORM="$(ls -d "$SDK"/platforms/android-* | sort -V | tail -1)/android.jar"
API=26
ABI="${ABI:-$(perfil android.abi)}"
case "$ABI" in
  armeabi-v7a) TRIPLE=armv7-linux-androideabi; CLANG=armv7a-linux-androideabi$API-clang ;;
  arm64-v8a)   TRIPLE=aarch64-linux-android;   CLANG=aarch64-linux-android$API-clang ;;
  x86_64)      TRIPLE=x86_64-linux-android;    CLANG=x86_64-linux-android$API-clang ;;
  *) echo "ABI desconocida: $ABI" >&2; exit 1 ;;
esac
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
ENVT="$(echo "$TRIPLE" | tr 'a-z-' 'A-Z_')"
export "CARGO_TARGET_${ENVT}_LINKER=$BIN/$CLANG"
export "CC_${TRIPLE//-/_}=$BIN/$CLANG"
export "CXX_${TRIPLE//-/_}=$BIN/${CLANG}++"
export "AR_${TRIPLE//-/_}=$BIN/llvm-ar"

PERFIL="${PERFIL:-release}"
cargo build --manifest-path "$MANIFIESTO" --lib --profile "$PERFIL" --target "$TRIPLE" \
  --no-default-features --features "android${RASGOS_APPS:+,$RASGOS_APPS}"
SO="$SALIDA_CARGO/$TRIPLE/$PERFIL/liboxido_os.so"

OUT=dist; TMP="$SALIDA_CARGO/apk-$ABI"
rm -rf "$TMP"; mkdir -p "$TMP/lib/$ABI" "$OUT"
cp "$SO" "$TMP/lib/$ABI/liboxido_os.so"
"$BIN/llvm-strip" --strip-unneeded "$TMP/lib/$ABI/liboxido_os.so"

# La única clase Java (OxidoActivity): javac + d8 → classes.dex.
mkdir -p "$TMP/clases" "$TMP/dex"
JAVAC="$(command -v javac || { ls "$HOME"/Android/jdk/bin/javac "$HOME"/Android/jdk/*/bin/javac 2>/dev/null || true; } | head -1)"
[ -x "$JAVAC" ] || { echo "falta javac (un JDK): instálalo o descomprime uno en ~/Android/jdk" >&2; exit 1; }
"$JAVAC" -nowarn --release 8 -cp "$PLATFORM" -d "$TMP/clases" $(find android/java -name '*.java') 2>&1 | grep -v "^warning\|^Note:" || true
"$BT/d8" --lib "$PLATFORM" --min-api $API --output "$TMP/dex" $(find "$TMP/clases" -name '*.class')
cp "$TMP/dex/classes.dex" "$TMP/classes.dex"

"$BT/aapt2" link -o "$TMP/base.apk" --manifest android/AndroidManifest.xml -I "$PLATFORM"
(cd "$TMP" && zip -q -r base.apk lib classes.dex)
"$BT/zipalign" -f -p 4 "$TMP/base.apk" "$TMP/aligned.apk"

KS=android/depuracion.keystore
if [ ! -f "$KS" ]; then
  keytool -genkeypair -keystore "$KS" -storepass oxidoos -keypass oxidoos -alias oxido \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Oxido OS (pruebas)" >/dev/null 2>&1
fi
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:oxidoos --key-pass pass:oxidoos --out "$OUT/oxido-os.apk" "$TMP/aligned.apk"
ls -lh "$OUT/oxido-os.apk"

if [ "${1:-}" = "instalar" ]; then
  # El nombre del paquete se escribe en un solo lugar: el manifiesto.
  PAQUETE="$(sed -n 's/.*package="\([^"]*\)".*/\1/p' android/AndroidManifest.xml)"
  ADB=(adb ${SERIE:+-s "$SERIE"})
  "${ADB[@]}" install -r "$OUT/oxido-os.apk"
  "${ADB[@]}" shell am start -n "$PAQUETE/.OxidoActivity"
fi
