package com.torchclient.game;

import android.app.Activity;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

public final class FilePicker extends Activity {
    private static final String EXTRA_DIR = "dir";
    private static final String EXTRA_TYPES = "types";
    private static final int REQUEST = 1;

    private static String result;

    public static boolean open(Activity activity, String dir, String types) {
        synchronized (FilePicker.class) {
            result = null;
        }
        Intent intent = new Intent(activity, FilePicker.class);
        intent.putExtra(EXTRA_DIR, dir);
        intent.putExtra(EXTRA_TYPES, types);
        try {
            activity.startActivity(intent);
            activity.overridePendingTransition(0, 0);
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    public static synchronized String take() {
        String out = result;
        result = null;
        return out;
    }

    private static synchronized void answer(String paths) {
        result = paths;
    }

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        if (saved != null) {
            return;
        }
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        pick.addCategory(Intent.CATEGORY_OPENABLE);
        pick.setType("*/*");
        String types = getIntent().getStringExtra(EXTRA_TYPES);
        if (types != null && !types.isEmpty()) {
            pick.putExtra(Intent.EXTRA_MIME_TYPES, types.split(","));
        }
        pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        try {
            startActivityForResult(pick, REQUEST);
        } catch (RuntimeException e) {
            answer("");
            close();
        }
    }

    @Override
    protected void onActivityResult(int request, int code, Intent data) {
        if (request != REQUEST) {
            return;
        }
        List<Uri> uris = new ArrayList<>();
        if (code == RESULT_OK && data != null) {
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    uris.add(clip.getItemAt(i).getUri());
                }
            } else if (data.getData() != null) {
                uris.add(data.getData());
            }
        }
        String dir = getIntent().getStringExtra(EXTRA_DIR);
        ContentResolver resolver = getContentResolver();
        new Thread(() -> {
            answer(copyAll(resolver, uris, dir));
            runOnUiThread(this::close);
        }, "file-picker").start();
    }

    private void close() {
        finish();
        overridePendingTransition(0, 0);
    }

    private static String copyAll(ContentResolver resolver, List<Uri> uris, String dir) {
        StringBuilder out = new StringBuilder();
        int n = 0;
        for (Uri uri : uris) {
            File target = new File(new File(dir, Integer.toString(n++)), nameOf(resolver, uri));
            if (copy(resolver, uri, target)) {
                if (out.length() > 0) {
                    out.append('\n');
                }
                out.append(target.getAbsolutePath());
            } else {
                target.delete();
            }
        }
        return out.toString();
    }

    private static boolean copy(ContentResolver resolver, Uri uri, File target) {
        File parent = target.getParentFile();
        if (parent != null && !parent.isDirectory() && !parent.mkdirs()) {
            return false;
        }
        try (InputStream in = resolver.openInputStream(uri);
             OutputStream out = new FileOutputStream(target)) {
            if (in == null) {
                return false;
            }
            byte[] buf = new byte[64 * 1024];
            int read;
            while ((read = in.read(buf)) > 0) {
                out.write(buf, 0, read);
            }
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    private static String nameOf(ContentResolver resolver, Uri uri) {
        String name = null;
        try (Cursor c = resolver.query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                name = c.getString(0);
            }
        } catch (Exception e) {
        }
        if (name == null) {
            name = "";
        }
        name = name.replaceAll("[/\\\\\\n\\r\\x00]", "_");
        if (name.isEmpty() || name.equals(".") || name.equals("..")) {
            name = "file";
        }
        return name;
    }
}
