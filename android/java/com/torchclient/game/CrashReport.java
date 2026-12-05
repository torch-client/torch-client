package com.torchclient.game;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Bundle;
import android.os.Process;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;

public final class CrashReport extends Activity {
    private static final String PREFS = "crash_report";
    private static final String SEEN_TIME = "seen_time";
    private static final String SEEN_LINE = "seen_line";
    private static final String SEEN_PANIC = "seen_panic";
    private static final int LOG_LINES = 1000;
    private static final int GAME_LOG_LINES = 300;
    private static final int CRASH_LINES = 200;
    private static final String RELEASES_URL = "https://github.com/torch-client/torch-client/releases/latest";
    private static final String OPENGL_APK = "torch-client-android-arm64-opengl.apk";
    private static final String NEW_ISSUE_URL = "https://github.com/torch-client/torch-client/issues/new?template=2-crash.yml";
    private static final int ISSUE_URL_LOG_CHARS = 6000;

    private boolean vulkanCrash;
    private static final int TRACE_CHARS = 100_000;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        String report;
        try {
            report = findCrash();
        } catch (Throwable t) {
            report = null;
        }
        if (report == null) {
            startGame();
            return;
        }
        show(report);
    }

    private void startGame() {
        Intent game = new Intent(this, android.app.NativeActivity.class);
        Bundle extras = getIntent().getExtras();
        if (extras != null) {
            game.putExtras(extras);
        }
        startActivity(game);
        overridePendingTransition(0, 0);
        finish();
    }

    private String findCrash() {
        SharedPreferences prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        SharedPreferences.Editor seen = prefs.edit();
        StringBuilder found = new StringBuilder();

        File panic = newestPanic();
        if (panic != null && panic.lastModified() > prefs.getLong(SEEN_PANIC, 0)) {
            seen.putLong(SEEN_PANIC, panic.lastModified());
            found.append("\n--- ").append(panic.getName()).append(" ---\n").append(readFile(panic));
        }

        if (Build.VERSION.SDK_INT >= 30) {
            ApplicationExitInfo exit = lastExit();
            if (exit != null && exit.getTimestamp() > prefs.getLong(SEEN_TIME, 0) && isCrash(exit.getReason())) {
                seen.putLong(SEEN_TIME, exit.getTimestamp());
                found.insert(0, exitText(exit));
            }
        } else {
            List<String> log = ownLog();
            String last = null;
            String me = " " + Process.myPid() + " ";
            for (String line : log) {
                if (!line.contains(me) && (line.contains("Fatal signal") || line.contains("= PANIC =") || line.contains("FATAL EXCEPTION"))) {
                    last = line;
                }
            }
            if (last != null && !last.equals(prefs.getString(SEEN_LINE, null))) {
                seen.putString(SEEN_LINE, last);
                found.insert(0, "Exit: " + last.trim() + "\n");
            }
        }

        if (found.length() == 0) {
            return null;
        }
        seen.apply();
        List<String> crash = crashLog();
        List<String> log = gameLog();
        vulkanCrash = isVulkanCrash(found.toString(), crash, log);
        StringBuilder out = header();
        out.append(found);
        appendSection(out, "crash", crash);
        appendSection(out, "log", log);
        return out.toString();
    }

    private static String exitText(ApplicationExitInfo exit) {
        StringBuilder out = new StringBuilder();
        out.append("Exit: ").append(reasonName(exit.getReason()));
        if (exit.getStatus() != 0) {
            out.append(" (status ").append(exit.getStatus()).append(')');
        }
        out.append('\n');
        out.append("Time: ").append(new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.ROOT).format(new Date(exit.getTimestamp()))).append('\n');
        if (exit.getDescription() != null) {
            out.append("Description: ").append(exit.getDescription()).append('\n');
        }
        if (exit.getReason() == ApplicationExitInfo.REASON_ANR) {
            String trace = trace(exit);
            if (trace != null) {
                out.append("\n--- ANR trace ---\n").append(trace).append('\n');
            }
        }
        return out.toString();
    }

    private File logsDir() {
        File base = getExternalFilesDir(null);
        if (base == null) {
            base = getFilesDir();
        }
        return new File(base, "logs");
    }

    private File newestPanic() {
        File[] files = logsDir().listFiles((dir, name) -> name.endsWith("-crash-log.txt"));
        File newest = null;
        if (files != null) {
            for (File f : files) {
                if (newest == null || f.lastModified() > newest.lastModified()) {
                    newest = f;
                }
            }
        }
        return newest;
    }

    private static String readFile(File f) {
        try (BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(f), StandardCharsets.UTF_8))) {
            StringBuilder out = new StringBuilder();
            String line;
            while ((line = r.readLine()) != null && out.length() < TRACE_CHARS) {
                out.append(line).append('\n');
            }
            return out.toString();
        } catch (Throwable t) {
            return "could not be read: " + t + "\n";
        }
    }

    private ApplicationExitInfo lastExit() {
        ActivityManager am = (ActivityManager) getSystemService(Context.ACTIVITY_SERVICE);
        List<ApplicationExitInfo> exits = am.getHistoricalProcessExitReasons(getPackageName(), 0, 8);
        for (ApplicationExitInfo e : exits) {
            if (getPackageName().equals(e.getProcessName())) {
                return e;
            }
        }
        return null;
    }

    private static boolean isCrash(int reason) {
        return reason == ApplicationExitInfo.REASON_CRASH
            || reason == ApplicationExitInfo.REASON_CRASH_NATIVE
            || reason == ApplicationExitInfo.REASON_ANR
            || reason == ApplicationExitInfo.REASON_INITIALIZATION_FAILURE;
    }

    private static String reasonName(int reason) {
        switch (reason) {
            case ApplicationExitInfo.REASON_CRASH:
                return "Java crash";
            case ApplicationExitInfo.REASON_CRASH_NATIVE:
                return "native crash";
            case ApplicationExitInfo.REASON_ANR:
                return "not responding (ANR)";
            case ApplicationExitInfo.REASON_INITIALIZATION_FAILURE:
                return "failed to start";
            default:
                return "reason " + reason;
        }
    }

    private static String trace(ApplicationExitInfo exit) {
        try (InputStream in = exit.getTraceInputStream()) {
            if (in == null) {
                return null;
            }
            BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8));
            StringBuilder out = new StringBuilder();
            String line;
            while ((line = r.readLine()) != null && out.length() < TRACE_CHARS) {
                out.append(line).append('\n');
            }
            return out.toString();
        } catch (Throwable t) {
            return null;
        }
    }

    private static boolean isVulkanCrash(String found, List<String> crash, List<String> log) {
        String[] markers = {"vulkan.", "libvulkan", "libGLES_mali", "libufwriter", "/vulkan/"};
        StringBuilder text = new StringBuilder(found);
        for (String line : crash) {
            text.append('\n').append(line);
        }
        String all = text.toString();
        for (String m : markers) {
            if (all.contains(m)) {
                return true;
            }
        }
        for (String line : log) {
            if (line.contains("Surface::configure") || line.contains("Invalid surface")) {
                return true;
            }
        }
        return false;
    }

    private boolean isOpenGlBuild() {
        try (InputStream in = getAssets().open("opengl")) {
            return true;
        } catch (Throwable t) {
            return false;
        }
    }

    private List<String> gameLog() {
        List<String> lines = new ArrayList<>();
        for (String name : new String[] {"latest.1.log", "latest.log"}) {
            File f = new File(logsDir(), name);
            if (!f.isFile()) {
                continue;
            }
            try (BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(f), StandardCharsets.UTF_8))) {
                String line;
                while ((line = r.readLine()) != null) {
                    lines.add(line);
                    if (lines.size() > GAME_LOG_LINES) {
                        lines.remove(0);
                    }
                }
            } catch (Throwable t) {
                lines.add(name + " could not be read: " + t);
            }
        }
        if (lines.isEmpty()) {
            lines.add("no log file: the game did not get as far as opening it");
        }
        return lines;
    }

    private static List<String> crashLog() {
        List<String> raw = new ArrayList<>();
        try {
            java.lang.Process p = Runtime.getRuntime().exec(new String[] {"logcat", "-d", "-b", "crash", "-v", "tag"});
            try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = r.readLine()) != null) {
                    raw.add(line);
                }
            }
            p.waitFor();
        } catch (Throwable t) {
            List<String> failed = new ArrayList<>();
            failed.add("logcat could not be read: " + t);
            return failed;
        }
        int start = -1;
        for (int i = 0; i < raw.size(); i++) {
            String line = raw.get(i);
            if (line.contains("Fatal signal") || line.contains("FATAL EXCEPTION")) {
                start = i;
            }
        }
        List<String> out = new ArrayList<>();
        if (start < 0) {
            out.add("nothing in the crash buffer");
            return out;
        }
        for (int i = start; i < raw.size() && out.size() < CRASH_LINES; i++) {
            String line = raw.get(i);
            int colon = line.indexOf(": ");
            String tag = colon > 2 ? line.substring(2, colon).trim() : "";
            String msg = colon >= 0 ? line.substring(colon + 2) : line;
            if (tag.equals("DEBUG")) {
                msg = tombstoneLine(msg.trim());
                if (msg == null) {
                    continue;
                }
            }
            out.add(msg);
        }
        return out;
    }

    private static String tombstoneLine(String msg) {
        if (msg.startsWith("#")) {
            return msg.replaceAll(" \\(BuildId: [0-9a-f]+\\)", "").replaceAll(" /\\S*/", " ");
        }
        if (msg.startsWith("pid:") || msg.startsWith("signal ") || msg.startsWith("Abort message") || msg.startsWith("Cause:")) {
            return msg;
        }
        return null;
    }

    private static List<String> ownLog() {
        List<String> lines = new ArrayList<>();
        try {
            java.lang.Process p = Runtime.getRuntime().exec(new String[] {"logcat", "-d", "-v", "threadtime", "-t", String.valueOf(LOG_LINES)});
            try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = r.readLine()) != null) {
                    lines.add(line);
                }
            }
            p.waitFor();
        } catch (Throwable t) {
            lines.add("logcat could not be read: " + t);
        }
        return lines;
    }

    private StringBuilder header() {
        StringBuilder out = new StringBuilder();
        String version = "?";
        try {
            version = getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (Throwable ignored) {
        }
        out.append("Torch Client ").append(version).append('\n');
        out.append("Device: ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL).append('\n');
        out.append("Android: ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n");
        out.append("ABI: ").append(Build.SUPPORTED_ABIS.length > 0 ? Build.SUPPORTED_ABIS[0] : "?").append('\n');
        out.append("Renderer: ").append(isOpenGlBuild() ? "OpenGL ES build" : "Vulkan").append('\n');
        out.append("GPU: ").append(gpu()).append('\n');
        return out;
    }

    private String gpu() {
        File f = new File(logsDir(), "gpu.txt");
        if (!f.isFile()) {
            return "unknown (the renderer did not start)";
        }
        try (BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(f), StandardCharsets.UTF_8))) {
            String line = r.readLine();
            return line != null ? line : "unknown (gpu.txt is empty)";
        } catch (Throwable t) {
            return "gpu.txt could not be read: " + t;
        }
    }

    private static void appendSection(StringBuilder out, String name, List<String> log) {
        out.append("\n--- ").append(name).append(" ---\n");
        for (String line : log) {
            out.append(line).append('\n');
        }
    }

    private void show(String report) {
        int pad = (int) (12 * getResources().getDisplayMetrics().density);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.rgb(24, 24, 24));
        root.setPadding(pad, pad, pad, pad);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int left, top, right, bottom;
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                left = bars.left;
                top = bars.top;
                right = bars.right;
                bottom = bars.bottom;
            } else {
                left = insets.getSystemWindowInsetLeft();
                top = insets.getSystemWindowInsetTop();
                right = insets.getSystemWindowInsetRight();
                bottom = insets.getSystemWindowInsetBottom();
                DisplayCutout cutout = insets.getDisplayCutout();
                if (cutout != null) {
                    left = Math.max(left, cutout.getSafeInsetLeft());
                    top = Math.max(top, cutout.getSafeInsetTop());
                    right = Math.max(right, cutout.getSafeInsetRight());
                    bottom = Math.max(bottom, cutout.getSafeInsetBottom());
                }
            }
            v.setPadding(pad + left, pad + top, pad + right, pad + bottom);
            return insets;
        });

        TextView title = new TextView(this);
        title.setText("Torch Client hit an error last time");
        title.setTextColor(Color.WHITE);
        title.setTextSize(20);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);

        TextView hint = new TextView(this);
        hint.setText("Report opens a GitHub issue with this report filled in. Copy or Share it if you report the bug somewhere else.");
        hint.setTextColor(Color.LTGRAY);
        hint.setPadding(0, pad / 2, 0, pad / 2);
        root.addView(hint);

        if (vulkanCrash && !isOpenGlBuild()) {
            TextView gl = new TextView(this);
            gl.setText("This crash came from your phone's graphics driver (Vulkan). "
                + "Try the OpenGL version: download " + OPENGL_APK + " from the releases page "
                + "and install it. It replaces this one and keeps your worlds and settings.");
            gl.setTextColor(Color.rgb(255, 200, 80));
            gl.setPadding(0, 0, 0, pad / 2);
            root.addView(gl);
            Button open = button("Open the releases page", v -> {
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(RELEASES_URL)));
                } catch (Throwable t) {
                    Toast.makeText(this, RELEASES_URL, Toast.LENGTH_LONG).show();
                }
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.bottomMargin = pad / 2;
            root.addView(open, lp);
        }

        TextView body = new TextView(this);
        body.setText(report);
        body.setTextColor(Color.rgb(220, 220, 220));
        body.setTypeface(Typeface.MONOSPACE);
        body.setTextSize(11);
        body.setTextIsSelectable(true);
        HorizontalScrollView wide = new HorizontalScrollView(this);
        wide.addView(body);
        ScrollView tall = new ScrollView(this);
        tall.setBackgroundColor(Color.BLACK);
        tall.addView(wide);
        root.addView(tall, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        LinearLayout buttons = new LinearLayout(this);
        buttons.setOrientation(LinearLayout.HORIZONTAL);
        buttons.setGravity(Gravity.END);
        buttons.setPadding(0, pad / 2, 0, 0);
        buttons.addView(button("Copy", v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText("Torch Client crash report", report));
            Toast.makeText(this, "Copied", Toast.LENGTH_SHORT).show();
        }));
        buttons.addView(button("Report", v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText("Torch Client crash report", report));
            String url = issueUrl(report);
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url)));
                Toast.makeText(this, "The full report is also copied", Toast.LENGTH_LONG).show();
            } catch (Throwable t) {
                Toast.makeText(this, "No browser to open; the report is copied", Toast.LENGTH_LONG).show();
            }
        }));
        buttons.addView(button("Share", v -> {
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("text/plain");
            send.putExtra(Intent.EXTRA_SUBJECT, "Torch Client crash report");
            send.putExtra(Intent.EXTRA_TEXT, report);
            startActivity(Intent.createChooser(send, "Share crash report"));
        }));
        buttons.addView(button("Continue", v -> startGame()));
        root.addView(buttons);

        setContentView(root);
    }

    private String issueUrl(String report) {
        String cut = "[cut to fit the link; the full report is on the clipboard, paste it over this]";
        int budget = ISSUE_URL_LOG_CHARS - android.net.Uri.encode("\n" + cut).length();
        StringBuilder logs = new StringBuilder();
        int used = 0;
        boolean whole = true;
        for (String line : report.split("\n", -1)) {
            int cost = android.net.Uri.encode(line + "\n").length();
            if (used + cost > budget) {
                whole = false;
                break;
            }
            logs.append(line).append('\n');
            used += cost;
        }
        if (!whole) {
            logs.append(cut);
        }
        String os = "Android " + Build.VERSION.RELEASE + ", " + Build.MANUFACTURER + " " + Build.MODEL;
        return NEW_ISSUE_URL
            + "&platform=Android"
            + "&os=" + android.net.Uri.encode(os)
            + "&logs=" + android.net.Uri.encode(logs.toString());
    }

    private Button button(String label, View.OnClickListener click) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setOnClickListener(click);
        return b;
    }
}
