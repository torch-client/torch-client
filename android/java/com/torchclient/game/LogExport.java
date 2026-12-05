package com.torchclient.game;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.provider.DocumentsContract;

public final class LogExport {
    private static String authority(Activity activity) {
        return activity.getPackageName() + ".documents";
    }

    public static boolean openFiles(Activity activity) {
        String authority = authority(activity);
        Intent root = new Intent(Intent.ACTION_VIEW);
        root.setDataAndType(DocumentsContract.buildRootUri(authority, GameFiles.ROOT),
                DocumentsContract.Root.MIME_TYPE_ITEM);
        Intent folder = new Intent(Intent.ACTION_VIEW);
        folder.setDataAndType(DocumentsContract.buildDocumentUri(authority, GameFiles.ROOT),
                DocumentsContract.Document.MIME_TYPE_DIR);
        for (Intent intent : new Intent[] {root, folder}) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_GRANT_READ_URI_PERMISSION);
            try {
                activity.startActivity(intent);
                return true;
            } catch (ActivityNotFoundException | SecurityException e) {
            }
        }
        return false;
    }

    public static boolean share(Activity activity, String id, String subject) {
        Uri uri = DocumentsContract.buildDocumentUri(authority(activity), id);
        Intent send = new Intent(Intent.ACTION_SEND);
        send.setType("text/plain");
        send.putExtra(Intent.EXTRA_STREAM, uri);
        send.putExtra(Intent.EXTRA_SUBJECT, subject);
        send.setClipData(ClipData.newRawUri(subject, uri));
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        Intent chooser = Intent.createChooser(send, subject);
        chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            activity.startActivity(chooser);
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            return false;
        }
    }

    public static String device() {
        return "Android " + Build.VERSION.RELEASE + ", " + Build.MANUFACTURER + " " + Build.MODEL;
    }
}
