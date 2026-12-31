package org.vpinball.mobile;

import android.app.Activity;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.net.Uri;
import android.os.*;
import android.util.Log;
import android.view.*;
import android.widget.Toast;
import java.io.IOException;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONArray;
import org.json.JSONObject;

/** System services only. Rust owns all player screens, hit testing and drawing. */
public final class MainActivity extends Activity implements SurfaceHolder.Callback, Choreographer.FrameCallback {
    static { System.loadLibrary("vpw_android"); }
    private static native void nativeSurface(Surface surface, String root, int width, int height, float density);
    private static native void nativeDetach();
    private static native void nativeDestroy();
    private static native String nativeEvent(String kind, String payload);
    private static native int nativeFrame(long milliseconds, float[] audio);

    private final AtomicBoolean queued = new AtomicBoolean();
    private volatile long latestFrameNanos;
    private final float[] samples = new float[4800];
    private final BundleDocuments documents = new BundleDocuments(this);
    private PlayerSurface surface;
    private Handler player;
    private volatile boolean ready, active;
    private AudioTrack audio;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        // Large table scripts and the parser need more stack than a default HandlerThread.
        CountDownLatch started = new CountDownLatch(1);
        new Thread(null, () -> {
            Looper.prepare();
            player = new Handler(Looper.myLooper());
            started.countDown();
            Looper.loop();
        }, "Pinball Vulkan", 16 << 20).start();
        await(started);
        runOnPlayer(() -> {
            try { documents.installScripts(); }
            catch (IOException e) { fail(e); }
        });
        surface = new PlayerSurface(this);
        setContentView(surface);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, () -> send("back", "null"));
        }
    }

    private static void await(CountDownLatch latch) {
        boolean interrupted = false;
        while (true) {
            try { latch.await(); break; }
            catch (InterruptedException e) { interrupted = true; }
        }
        if (interrupted) Thread.currentThread().interrupt();
    }

    private void fail(Exception e) {
        Log.e("VPINBALL", "Player initialization failed", e);
        runOnUiThread(() -> {
            Toast.makeText(this, e.toString(), Toast.LENGTH_LONG).show();
            finish();
        });
    }

    @Override public void onWindowFocusChanged(boolean focus) {
        super.onWindowFocusChanged(focus);
        if (focus) getWindow().getDecorView().setSystemUiVisibility(
            View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
    }

    @Override public void onBackPressed() { send("back", "null"); }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        documents.result(request, result, data);
    }

    void runOnPlayer(Runnable task) { player.post(task); }
    void search(String text) { send("search", JSONObject.quote(text)); }
    void send(String kind, String data) { runOnPlayer(() -> event(kind, data)); }

    void event(String kind, String data) {
        String effect = nativeEvent(kind, data);
        if (effect == null) return;
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) return;
            try {
                JSONArray command = new JSONArray(effect);
                switch (command.getString(0)) {
                    case "exit": finish(); break;
                    case "pickFiles": documents.pick(); break;
                    case "save": documents.save(command.getString(1)); break;
                    case "editText": surface.edit(command.getString(1)); break;
                    case "openLink": startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(command.getString(1)))); break;
                }
            } catch (Exception e) { send("error", JSONObject.quote(e.toString())); }
        });
    }

    @Override public void surfaceCreated(SurfaceHolder holder) {}
    @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        Surface window = holder.getSurface();
        float density = surface.density();
        ready = true;
        runOnPlayer(() -> {
            if (!ready || !window.isValid()) return;
            try { nativeSurface(window, getFilesDir().getAbsolutePath(), width, height, density); }
            catch (RuntimeException e) { fail(e); }
        });
    }

    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        ready = false;
        CountDownLatch detached = new CountDownLatch(1);
        runOnPlayer(() -> {
            try { nativeDetach(); }
            finally { detached.countDown(); }
        });
        await(detached);
    }

    @Override protected void onResume() {
        super.onResume();
        active = true;
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override protected void onPause() {
        active = false;
        Choreographer.getInstance().removeFrameCallback(this);
        runOnPlayer(() -> {
            event("suspend", "null");
            stopAudio();
        });
        super.onPause();
    }

    @Override protected void onDestroy() {
        runOnPlayer(() -> {
            stopAudio();
            nativeDestroy();
            Looper.myLooper().quitSafely();
        });
        super.onDestroy();
    }

    @Override public void doFrame(long frameNanos) {
        if (!active) return;
        Choreographer.getInstance().postFrameCallback(this);
        latestFrameNanos = frameNanos;
        scheduleFrame();
    }

    private void scheduleFrame() {
        if (active && ready && queued.compareAndSet(false, true)) runOnPlayer(this::renderLatest);
    }

    private void renderLatest() {
        long timestamp = latestFrameNanos;
        try {
            if (!active || !ready) return;
            int count = nativeFrame(timestamp / 1000000, samples);
            if (count > 0) play(count);
            else stopAudio();
        } finally {
            // Keep the newest missed vsync. Queue behind any pending touch
            // events instead of waiting an extra refresh or replaying stale frames.
            queued.set(false);
            if (timestamp != latestFrameNanos) scheduleFrame();
        }
    }

    private void play(int count) {
        if (audio == null) {
            int channels = AudioFormat.CHANNEL_OUT_STEREO, encoding = AudioFormat.ENCODING_PCM_FLOAT;
            int bytes = AudioTrack.getMinBufferSize(48000, channels, encoding);
            audio = new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).build())
                .setAudioFormat(new AudioFormat.Builder().setSampleRate(48000).setEncoding(encoding)
                    .setChannelMask(channels).build())
                .setBufferSizeInBytes(Math.max(bytes, samples.length * 4)).build();
            audio.play();
        }
        audio.write(samples, 0, count, AudioTrack.WRITE_NON_BLOCKING);
    }

    private void stopAudio() {
        if (audio == null) return;
        audio.pause();
        audio.flush();
        audio.release();
        audio = null;
    }
}
