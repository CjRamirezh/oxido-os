package cl.oxido.os;

import android.app.NativeActivity;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * La única pieza en Java de Óxido OS: una NativeActivity que oculta las barras de
 * Android (estado y navegación) para que el sistema en Rust ocupe la pantalla entera,
 * y que responde a Rust tres preguntas sobre el equipo (batería, Wi-Fi, brillo).
 * Todo lo demás vive en liboxido_os.so.
 */
public class OxidoActivity extends NativeActivity implements Runnable {
    private volatile float brilloPedido = 1f;

    @Override
    protected void onCreate(Bundle estado) {
        super.onCreate(estado);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
        }
        ocultarBarras();
    }

    @Override
    public void onWindowFocusChanged(boolean conFoco) {
        super.onWindowFocusChanged(conFoco);
        if (conFoco) {
            ocultarBarras();
        }
    }

    @SuppressWarnings("deprecation")
    private void ocultarBarras() {
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController c = decor.getWindowInsetsController();
            if (c != null) {
                c.hide(WindowInsets.Type.systemBars());
                c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    | View.SYSTEM_UI_FLAG_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
    }

    /** Estado del equipo para Rust: "bateria=66;cargando=1;wifi=1". */
    public String estado() {
        StringBuilder sb = new StringBuilder();
        try {
            Intent i = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            if (i != null) {
                int nivel = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
                int escala = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
                int enchufe = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0);
                if (nivel >= 0 && escala > 0) {
                    sb.append("bateria=").append(nivel * 100 / escala).append(';');
                }
                sb.append("cargando=").append(enchufe != 0 ? 1 : 0).append(';');
            }
        } catch (Exception e) {
            // Sin dato de batería: Rust lo deja como desconocido.
        }
        try {
            ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
            Network red = cm.getActiveNetwork();
            NetworkCapabilities nc = red == null ? null : cm.getNetworkCapabilities(red);
            boolean wifi = nc != null && nc.hasTransport(NetworkCapabilities.TRANSPORT_WIFI);
            sb.append("wifi=").append(wifi ? 1 : 0).append(';');
        } catch (Exception e) {
            // Sin permiso o sin servicio: desconocido.
        }
        return sb.toString();
    }

    /** Brillo de la pantalla mientras Óxido OS está delante (0 a 1). Lo llama Rust. */
    public void brillo(float nivel) {
        brilloPedido = nivel;
        runOnUiThread(this);
    }

    /** Aplica el brillo pedido (en el hilo de la interfaz, como exige Android). */
    @Override
    public void run() {
        WindowManager.LayoutParams lp = getWindow().getAttributes();
        lp.screenBrightness = Math.max(0.02f, Math.min(1f, brilloPedido));
        getWindow().setAttributes(lp);
    }
}
