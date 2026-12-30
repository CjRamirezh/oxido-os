package io.github.cjramirezh.oxido;

import android.app.NativeActivity;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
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

    /** Apps de Android que se pueden abrir: una por línea, "nombre<TAB>paquete". Lo llama Rust. */
    public String apps() {
        StringBuilder sb = new StringBuilder();
        try {
            PackageManager pm = getPackageManager();
            Intent i = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
            for (ResolveInfo ri : pm.queryIntentActivities(i, 0)) {
                String paquete = ri.activityInfo.packageName;
                if (paquete.equals(getPackageName())) {
                    continue;
                }
                String nombre = String.valueOf(ri.loadLabel(pm)).replace('\t', ' ').replace('\n', ' ');
                sb.append(nombre).append('\t').append(paquete).append('\n');
            }
        } catch (Exception e) {
            // Sin lista: Rust muestra cero apps.
        }
        return sb.toString();
    }

    /** Abre una app de Android por su paquete. Lo llama Rust. */
    public boolean abrir(String paquete) {
        try {
            Intent i = getPackageManager().getLaunchIntentForPackage(paquete);
            if (i == null) {
                return false;
            }
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(i);
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    /** Abre los Ajustes de Android. Lo llama Rust. */
    public void ajustes() {
        try {
            startActivity(new Intent(android.provider.Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Exception e) {
            // Sin Ajustes no hay nada que abrir.
        }
    }

    /** Si Android destruye la actividad, el proceso termina: la próxima vez arranca limpio. */
    @Override
    protected void onDestroy() {
        super.onDestroy();
        if (!isChangingConfigurations()) {
            android.os.Process.killProcess(android.os.Process.myPid());
        }
    }

    /** Como pantalla de inicio, «atrás» no debe cerrar Óxido OS (Rust recibe la tecla igual). */
    @Override
    public void onBackPressed() {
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
