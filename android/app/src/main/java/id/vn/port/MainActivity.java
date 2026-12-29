package id.vn.port;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;
import android.opengl.GLES20;
import android.opengl.GLSurfaceView;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.Settings;
import android.view.MotionEvent;
import android.widget.EditText;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.FloatBuffer;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

public class MainActivity extends Activity {
    static { System.loadLibrary("vnjni"); }
    static native void nativeOpen(String dir, String font);
    static native int nativeAdvance(ByteBuffer out);
    static native String nativeChoices();
    static native void nativeChoose(int n);

    static final int W = 1280, H = 720;
    private final ByteBuffer frame = ByteBuffer.allocateDirect(W * H * 4);
    private final ExecutorService engine = Executors.newSingleThreadExecutor();
    private GLSurfaceView view;
    private boolean started, opened, busy;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        view = new GLSurfaceView(this) {
            @Override public boolean onTouchEvent(MotionEvent e) {
                if (e.getAction() == MotionEvent.ACTION_UP && opened) advance();
                return true;
            }
        };
        view.setEGLContextClientVersion(2);
        view.setPreserveEGLContextOnPause(true);
        view.setRenderer(new Screen());
        view.setRenderMode(GLSurfaceView.RENDERMODE_WHEN_DIRTY);
        setContentView(view);
    }

    @Override protected void onResume() {
        super.onResume();
        view.onResume();
        if (started) return;
        if (Build.VERSION.SDK_INT >= 30 && !Environment.isExternalStorageManager()) {
            startActivity(new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:" + getPackageName())));
            return;
        }
        if (Build.VERSION.SDK_INT < 30
                && checkSelfPermission("android.permission.READ_EXTERNAL_STORAGE") != 0) {
            requestPermissions(new String[] {"android.permission.READ_EXTERNAL_STORAGE"}, 1);
            return;
        }
        started = true;
        askFolder();
    }

    @Override protected void onPause() {
        view.onPause();
        super.onPause();
    }

    private void askFolder() {
        EditText input = new EditText(this);
        input.setSingleLine();
        input.setText(getPreferences(0).getString("dir", "/storage/emulated/0/vn/haison2"));
        new AlertDialog.Builder(this).setTitle("Folder game").setView(input).setCancelable(false)
                .setPositiveButton("Buka", (d, w) -> open(input.getText().toString().trim())).show();
    }

    private void open(String dir) {
        getPreferences(0).edit().putString("dir", dir).apply();
        busy = true;
        engine.execute(() -> {
            try {
                nativeOpen(dir, "/system/fonts/NotoSansCJK-Regular.ttc");
                runOnUiThread(() -> { opened = true; busy = false; advance(); });
            } catch (RuntimeException e) {
                fail(e, this::askFolder);
            }
        });
    }

    private void advance() {
        if (busy) return;
        busy = true;
        engine.execute(() -> {
            try {
                int result;
                synchronized (frame) { result = nativeAdvance(frame); }
                if (result == 0) {
                    view.requestRender();
                    runOnUiThread(() -> busy = false);
                } else if (result == 1) {
                    String[] list = nativeChoices().split("\n");
                    runOnUiThread(() -> new AlertDialog.Builder(this).setCancelable(false)
                            .setItems(list, (d, n) -> engine.execute(() -> {
                                nativeChoose(n);
                                runOnUiThread(() -> { busy = false; advance(); });
                            })).show());
                } else {
                    fail(new RuntimeException("Tamat"), null);
                }
            } catch (RuntimeException e) {
                fail(e, null);
            }
        });
    }

    private void fail(RuntimeException e, Runnable next) {
        runOnUiThread(() -> new AlertDialog.Builder(this).setMessage(e.getMessage()).setCancelable(false)
                .setPositiveButton("OK", (d, w) -> { busy = false; if (next != null) next.run(); }).show());
    }

    /** Satu texture 1280x720 ditempel ke layar, dengan garis hitam agar rasio 16:9 tetap. */
    private class Screen implements GLSurfaceView.Renderer {
        private int program, texture, width, height;
        private final FloatBuffer quad = ByteBuffer.allocateDirect(64).order(ByteOrder.nativeOrder()).asFloatBuffer();

        @Override public void onSurfaceCreated(GL10 gl, EGLConfig config) {
            program = GLES20.glCreateProgram();
            attach(GLES20.GL_VERTEX_SHADER,
                    "attribute vec2 p;attribute vec2 t;varying vec2 v;void main(){v=t;gl_Position=vec4(p,0,1);}");
            attach(GLES20.GL_FRAGMENT_SHADER,
                    "precision mediump float;uniform sampler2D s;varying vec2 v;void main(){gl_FragColor=vec4(texture2D(s,v).rgb,1);}");
            GLES20.glLinkProgram(program);
            // x, y, u, v: baris pertama buffer = bagian atas layar
            quad.position(0);
            quad.put(new float[] {-1, -1, 0, 1,  1, -1, 1, 1,  -1, 1, 0, 0,  1, 1, 1, 0});
            int[] id = new int[1];
            GLES20.glGenTextures(1, id, 0);
            texture = id[0];
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, texture);
            param(GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR);
            param(GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR);
            param(GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE);
            param(GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE);
            GLES20.glTexImage2D(GLES20.GL_TEXTURE_2D, 0, GLES20.GL_RGBA, W, H, 0,
                    GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, null);
        }

        private void param(int key, int value) { GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, key, value); }

        private void attach(int type, String source) {
            int shader = GLES20.glCreateShader(type);
            GLES20.glShaderSource(shader, source);
            GLES20.glCompileShader(shader);
            GLES20.glAttachShader(program, shader);
        }

        @Override public void onSurfaceChanged(GL10 gl, int w, int h) { width = w; height = h; }

        @Override public void onDrawFrame(GL10 gl) {
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT);
            float scale = Math.min(width / (float) W, height / (float) H);
            int vw = Math.round(W * scale), vh = Math.round(H * scale);
            GLES20.glViewport((width - vw) / 2, (height - vh) / 2, vw, vh);
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, texture);
            synchronized (frame) {
                frame.position(0);
                GLES20.glTexSubImage2D(GLES20.GL_TEXTURE_2D, 0, 0, 0, W, H,
                        GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, frame);
            }
            GLES20.glUseProgram(program);
            int p = GLES20.glGetAttribLocation(program, "p"), t = GLES20.glGetAttribLocation(program, "t");
            quad.position(0);
            GLES20.glVertexAttribPointer(p, 2, GLES20.GL_FLOAT, false, 16, quad);
            quad.position(2);
            GLES20.glVertexAttribPointer(t, 2, GLES20.GL_FLOAT, false, 16, quad);
            GLES20.glEnableVertexAttribArray(p);
            GLES20.glEnableVertexAttribArray(t);
            GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4);
        }
    }
}
