package org.vpinball.mobile;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import java.io.*;
import java.util.Objects;
import org.json.JSONArray;
import org.json.JSONObject;

/** Copy only user-selected documents. No shared storage permission is required. */
final class BundleDocuments {
    private static final int OPEN = 10, SAVE = 11;
    private final MainActivity host;
    private String exportName;

    BundleDocuments(MainActivity host) { this.host = host; }

    void pick() {
        host.startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), OPEN);
    }

    void save(String name) {
        exportName = name;
        host.startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE).setType("application/octet-stream")
            .putExtra(Intent.EXTRA_TITLE, name), SAVE);
    }

    private String displayName(Uri uri) throws IOException {
        String[] columns = {OpenableColumns.DISPLAY_NAME};
        try (Cursor cursor = host.getContentResolver().query(uri, columns, null, null, null)) {
            if (cursor == null || !cursor.moveToFirst() || cursor.isNull(0))
                throw new IOException("Missing bundle name");
            return cursor.getString(0);
        }
    }

    void result(int request, int result, Intent data) {
        if (result != Activity.RESULT_OK || data == null || data.getData() == null) {
            if (request == SAVE) host.send("bundle", new JSONArray().put("error").put("Export cancelled").toString());
            return;
        }
        Uri uri = data.getData();
        String name = exportName;
        host.runOnPlayer(() -> {
            File incoming = new File(host.getFilesDir(), "incoming.tmp");
            try {
                if (request == OPEN) {
                    String title = displayName(uri);
                    try (InputStream source = host.getContentResolver().openInputStream(uri);
                         OutputStream out = new FileOutputStream(incoming)) {
                        copy(source, out);
                    }
                    host.event("incoming", JSONObject.quote(title));
                } else if (request == SAVE && name != null) {
                    File bundle = new File(new File(host.getFilesDir(), "tables"), name);
                    try (InputStream source = new FileInputStream(bundle);
                         OutputStream out = host.getContentResolver().openOutputStream(uri, "wt")) {
                        copy(source, out);
                    }
                    host.event("bundle", new JSONArray().put("saved").put(name).put(bundle.length()).toString());
                }
            } catch (Exception e) {
                if (request == OPEN) incoming.delete();
                host.event("error", JSONObject.quote(e.toString()));
            }
        });
    }

    void installScripts() throws IOException {
        File scripts = new File(host.getFilesDir(), "scripts");
        if (!scripts.isDirectory() && !scripts.mkdirs()) throw new IOException("Cannot install scripts");
        for (String name : Objects.requireNonNull(host.getAssets().list("scripts"))) {
            try (InputStream source = host.getAssets().open("scripts/" + name);
                 OutputStream out = new FileOutputStream(new File(scripts, name))) {
                copy(source, out);
            }
        }
    }

    private static void copy(InputStream source, OutputStream destination) throws IOException {
        if (source == null || destination == null) throw new IOException("Document unavailable");
        byte[] buffer = new byte[65536];
        int count;
        while ((count = source.read(buffer)) != -1) destination.write(buffer, 0, count);
    }
}
