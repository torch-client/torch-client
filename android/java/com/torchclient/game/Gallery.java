package com.torchclient.game;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;

import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

public final class Gallery {
    private static final String FOLDER = "Torch Client";

    private static Uri pending;

    public static boolean savePng(Activity activity, String source, String name) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return false;
        }
        ContentResolver resolver = activity.getContentResolver();
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        values.put(MediaStore.MediaColumns.MIME_TYPE, "image/png");
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/" + FOLDER);
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri uri;
        try {
            uri = resolver.insert(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values);
        } catch (RuntimeException e) {
            return false;
        }
        if (uri == null) {
            return false;
        }
        try (InputStream in = new FileInputStream(source);
             OutputStream out = resolver.openOutputStream(uri)) {
            if (out == null) {
                throw new java.io.IOException("no output stream");
            }
            byte[] buf = new byte[64 * 1024];
            int read;
            while ((read = in.read(buf)) > 0) {
                out.write(buf, 0, read);
            }
        } catch (Exception e) {
            resolver.delete(uri, null, null);
            return false;
        }
        values.clear();
        values.put(MediaStore.MediaColumns.IS_PENDING, 0);
        resolver.update(uri, values, null, null);
        return true;
    }

    public static synchronized int openDownload(Activity activity, String name, String mime) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || pending != null) {
            return -1;
        }
        ContentResolver resolver = activity.getContentResolver();
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        values.put(MediaStore.MediaColumns.MIME_TYPE, mime);
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/" + FOLDER);
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri uri;
        try {
            uri = resolver.insert(MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values);
        } catch (RuntimeException e) {
            return -1;
        }
        if (uri == null) {
            return -1;
        }
        try {
            ParcelFileDescriptor fd = resolver.openFileDescriptor(uri, "w");
            if (fd == null) {
                throw new java.io.IOException("no descriptor");
            }
            pending = uri;
            return fd.detachFd();
        } catch (Exception e) {
            resolver.delete(uri, null, null);
            return -1;
        }
    }

    public static synchronized String closeDownload(Activity activity, boolean keep) {
        Uri uri = pending;
        pending = null;
        if (uri == null) {
            return null;
        }
        ContentResolver resolver = activity.getContentResolver();
        if (!keep) {
            resolver.delete(uri, null, null);
            return null;
        }
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.IS_PENDING, 0);
        resolver.update(uri, values, null, null);
        try (Cursor c = resolver.query(uri, new String[] {MediaStore.MediaColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                return c.getString(0);
            }
        } catch (RuntimeException e) {
        }
        return "";
    }
}
