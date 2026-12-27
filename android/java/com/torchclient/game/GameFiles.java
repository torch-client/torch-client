package com.torchclient.game;

import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;

public final class GameFiles extends DocumentsProvider {
    static final String ROOT = "root";
    private static final List<String> SHOWN =
            Arrays.asList("saves", "replays", "resourcepacks", "mods", "mod-data", "logs");
    private static final List<String> WRITABLE = Arrays.asList("resourcepacks", "mods", "mod-data");

    private static final String[] ROOT_COLUMNS = {
        Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE, Root.COLUMN_FLAGS,
        Root.COLUMN_ICON, Root.COLUMN_MIME_TYPES, Root.COLUMN_AVAILABLE_BYTES
    };
    private static final String[] DOCUMENT_COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_FLAGS, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED
    };

    @Override
    public boolean onCreate() {
        return true;
    }

    private File base() {
        Context context = getContext();
        File external = context.getExternalFilesDir(null);
        return external != null ? external : context.getFilesDir();
    }

    private String authority() {
        return getContext().getPackageName() + ".documents";
    }

    private String title() {
        Context context = getContext();
        return context.getApplicationInfo().loadLabel(context.getPackageManager()).toString();
    }

    private static List<String> parts(String id) throws FileNotFoundException {
        if (ROOT.equals(id)) {
            return new ArrayList<>();
        }
        List<String> parts = Arrays.asList(id.split("/", -1));
        if (!SHOWN.contains(parts.get(0))) {
            throw new FileNotFoundException(id);
        }
        for (String part : parts) {
            if (!validName(part)) {
                throw new FileNotFoundException(id);
            }
        }
        return parts;
    }

    private static boolean validName(String name) {
        return !name.isEmpty() && !".".equals(name) && !"..".equals(name)
                && name.indexOf('/') < 0 && name.indexOf('\\') < 0 && name.indexOf('\0') < 0;
    }

    private File file(String id) throws FileNotFoundException {
        File base = base();
        File file = ROOT.equals(id) ? base : new File(base, String.join("/", parts(id)));
        try {
            String root = base.getCanonicalPath();
            String path = file.getCanonicalPath();
            if (!path.equals(root) && !path.startsWith(root + File.separator)) {
                throw new FileNotFoundException(id);
            }
        } catch (IOException e) {
            throw new FileNotFoundException(id);
        }
        return file;
    }

    private static String parent(String id) {
        int slash = id.lastIndexOf('/');
        return slash < 0 ? ROOT : id.substring(0, slash);
    }

    private static String child(String parent, String name) {
        return ROOT.equals(parent) ? name : parent + "/" + name;
    }

    private static boolean writable(String id) {
        int slash = id.indexOf('/');
        return slash > 0 && WRITABLE.contains(id.substring(0, slash));
    }

    private static boolean takesNew(String id) {
        return WRITABLE.contains(id) || writable(id);
    }

    private void changed(String folderId) {
        getContext().getContentResolver().notifyChange(
                DocumentsContract.buildChildDocumentsUri(authority(), folderId), null);
    }

    @Override
    public Cursor queryRoots(String[] projection) {
        MatrixCursor cursor = new MatrixCursor(projection == null ? ROOT_COLUMNS : projection);
        MatrixCursor.RowBuilder row = cursor.newRow();
        row.add(Root.COLUMN_ROOT_ID, ROOT);
        row.add(Root.COLUMN_DOCUMENT_ID, ROOT);
        row.add(Root.COLUMN_TITLE, title());
        row.add(Root.COLUMN_FLAGS,
                Root.FLAG_LOCAL_ONLY | Root.FLAG_SUPPORTS_CREATE | Root.FLAG_SUPPORTS_IS_CHILD);
        row.add(Root.COLUMN_ICON, getContext().getApplicationInfo().icon);
        row.add(Root.COLUMN_MIME_TYPES, "*/*");
        row.add(Root.COLUMN_AVAILABLE_BYTES, base().getUsableSpace());
        return cursor;
    }

    @Override
    public Cursor queryDocument(String id, String[] projection) throws FileNotFoundException {
        MatrixCursor cursor = new MatrixCursor(projection == null ? DOCUMENT_COLUMNS : projection);
        addRow(cursor, id);
        return cursor;
    }

    @Override
    public Cursor queryChildDocuments(String id, String[] projection, String sortOrder)
            throws FileNotFoundException {
        MatrixCursor cursor = new MatrixCursor(projection == null ? DOCUMENT_COLUMNS : projection);
        List<String> names = new ArrayList<>();
        if (ROOT.equals(id)) {
            for (String name : SHOWN) {
                new File(base(), name).mkdirs();
                names.add(name);
            }
        } else {
            String[] listed = file(id).list();
            if (listed == null) {
                throw new FileNotFoundException(id);
            }
            Arrays.sort(listed);
            names.addAll(Arrays.asList(listed));
        }
        for (String name : names) {
            if (!validName(name)) {
                continue;
            }
            try {
                addRow(cursor, child(id, name));
            } catch (FileNotFoundException e) {
            }
        }
        cursor.setNotificationUri(getContext().getContentResolver(),
                DocumentsContract.buildChildDocumentsUri(authority(), id));
        return cursor;
    }

    private void addRow(MatrixCursor cursor, String id) throws FileNotFoundException {
        File file = file(id);
        boolean directory = file.isDirectory();
        if (!directory && !file.isFile()) {
            throw new FileNotFoundException(id);
        }
        int flags = 0;
        if (directory && takesNew(id)) {
            flags |= Document.FLAG_DIR_SUPPORTS_CREATE;
        }
        if (writable(id)) {
            flags |= Document.FLAG_SUPPORTS_DELETE | Document.FLAG_SUPPORTS_RENAME;
            if (!directory) {
                flags |= Document.FLAG_SUPPORTS_WRITE;
            }
        }
        MatrixCursor.RowBuilder row = cursor.newRow();
        row.add(Document.COLUMN_DOCUMENT_ID, id);
        row.add(Document.COLUMN_DISPLAY_NAME, ROOT.equals(id) ? title() : file.getName());
        row.add(Document.COLUMN_MIME_TYPE, directory ? Document.MIME_TYPE_DIR : mimeType(file.getName()));
        row.add(Document.COLUMN_FLAGS, flags);
        row.add(Document.COLUMN_SIZE, directory ? null : Long.valueOf(file.length()));
        row.add(Document.COLUMN_LAST_MODIFIED, file.lastModified());
    }

    private static String mimeType(String name) {
        int dot = name.lastIndexOf('.');
        String extension = dot < 0 ? "" : name.substring(dot + 1).toLowerCase(Locale.ROOT);
        switch (extension) {
            case "zip":
                return "application/zip";
            case "json":
                return "application/json";
            case "txt":
            case "log":
            case "mcmeta":
            case "properties":
            case "lua":
            case "luau":
                return "text/plain";
            default:
                String known = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
                return known != null ? known : "application/octet-stream";
        }
    }

    @Override
    public boolean isChildDocument(String parent, String child) {
        return ROOT.equals(parent) ? !ROOT.equals(child) : child.startsWith(parent + "/");
    }

    @Override
    public DocumentsContract.Path findDocumentPath(String parent, String child)
            throws FileNotFoundException {
        parts(child);
        List<String> path = new ArrayList<>();
        String from = parent == null ? ROOT : parent;
        for (String at = child; ; at = parent(at)) {
            path.add(0, at);
            if (at.equals(from)) {
                break;
            }
            if (ROOT.equals(at)) {
                throw new FileNotFoundException(child);
            }
        }
        return new DocumentsContract.Path(parent == null ? ROOT : null, path);
    }

    @Override
    public ParcelFileDescriptor openDocument(final String id, String mode, CancellationSignal signal)
            throws FileNotFoundException {
        if (signal != null) {
            signal.throwIfCanceled();
        }
        boolean write = mode.indexOf('w') >= 0 || mode.indexOf('a') >= 0;
        if (write && !writable(id)) {
            throw new FileNotFoundException(id + " is read only");
        }
        File file = file(id);
        if (!file.isFile()) {
            throw new FileNotFoundException(id);
        }
        int flags = ParcelFileDescriptor.parseMode(mode);
        if (!write) {
            return ParcelFileDescriptor.open(file, flags);
        }
        try {
            return ParcelFileDescriptor.open(file, flags, new Handler(Looper.getMainLooper()),
                    e -> changed(parent(id)));
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
    }

    @Override
    public String createDocument(String parent, String mimeType, String name)
            throws FileNotFoundException {
        if (!takesNew(parent) || !validName(name)) {
            throw new FileNotFoundException(child(parent, name));
        }
        File folder = file(parent);
        boolean directory = Document.MIME_TYPE_DIR.equals(mimeType);
        String free = freeName(folder, name);
        File made = new File(folder, free);
        try {
            boolean ok = directory ? made.mkdir() : made.createNewFile();
            if (!ok) {
                throw new IOException("could not create " + free);
            }
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
        changed(parent);
        return child(parent, free);
    }

    private static String freeName(File folder, String name) {
        if (!new File(folder, name).exists()) {
            return name;
        }
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        String ext = dot > 0 ? name.substring(dot) : "";
        for (int n = 1; ; n++) {
            String candidate = stem + " (" + n + ")" + ext;
            if (!new File(folder, candidate).exists()) {
                return candidate;
            }
        }
    }

    @Override
    public String renameDocument(String id, String name) throws FileNotFoundException {
        if (!writable(id) || !validName(name)) {
            throw new FileNotFoundException(id);
        }
        File from = file(id);
        String folder = parent(id);
        File to = new File(file(folder), name);
        if (to.exists() || !from.renameTo(to)) {
            throw new FileNotFoundException("could not rename " + id);
        }
        changed(folder);
        return child(folder, name);
    }

    @Override
    public void deleteDocument(String id) throws FileNotFoundException {
        if (!writable(id)) {
            throw new FileNotFoundException(id + " is read only");
        }
        try {
            delete(file(id));
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
        changed(parent(id));
    }

    private static void delete(File file) throws IOException {
        if (file.isDirectory() && !Files.isSymbolicLink(file.toPath())) {
            File[] children = file.listFiles();
            if (children != null) {
                for (File child : children) {
                    delete(child);
                }
            }
        }
        Files.deleteIfExists(file.toPath());
    }
}
