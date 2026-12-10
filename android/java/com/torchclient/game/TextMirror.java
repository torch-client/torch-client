package com.torchclient.game;

import android.app.Activity;
import android.content.Context;
import android.graphics.Color;
import android.os.Build;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.Selection;
import android.text.Spanned;
import android.text.TextWatcher;
import android.view.ActionMode;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import java.util.ArrayList;

public final class TextMirror {
    private static final int RAW = 0;
    private static final int PLAIN = 1;
    private static final int PROSE = 2;

    private static final int QUEUE_CAP = 256;

    private static final ArrayList<String> queue = new ArrayList<>();

    private static Editor view;
    private static Activity owner;
    private static int gen;
    private static int hides;

    private TextMirror() {
    }

    public static void apply(final Activity activity, final int g, final int mode, final boolean multiline,
            final int maxLen, final boolean setText, final String text, final int selStart, final int selEnd,
            final boolean raise) {
        activity.runOnUiThread(() -> {
            try {
                applyOnUi(activity, g, mode, multiline, maxLen, setText, text, selStart, selEnd, raise);
            } catch (Throwable t) {
                enqueue("X" + t);
            }
        });
    }

    public static void hide(final Activity activity, final int g) {
        activity.runOnUiThread(() -> {
            try {
                hideOnUi(activity, g);
            } catch (Throwable t) {
                enqueue("X" + t);
            }
        });
    }

    public static synchronized String[] drain() {
        if (queue.isEmpty()) {
            return null;
        }
        String[] out = queue.toArray(new String[0]);
        queue.clear();
        return out;
    }

    private static synchronized void enqueue(String event) {
        if (queue.size() >= QUEUE_CAP) {
            queue.remove(0);
        }
        queue.add(event);
    }

    private static synchronized void enqueueEdit(int g, String event) {
        int last = queue.size() - 1;
        if (last >= 0 && queue.get(last).startsWith("E" + g + " ")) {
            queue.set(last, event);
        } else {
            enqueue(event);
        }
    }

    private static InputMethodManager imm(Context context) {
        return (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    private static Editor editor(Activity activity) {
        if (view != null && owner == activity) {
            return view;
        }
        if (view != null && view.getParent() instanceof ViewGroup) {
            ((ViewGroup) view.getParent()).removeView(view);
        }
        owner = activity;
        view = new Editor(activity);
        activity.addContentView(view, new FrameLayout.LayoutParams(1, 1, Gravity.TOP | Gravity.START));
        return view;
    }

    private static void applyOnUi(Activity activity, int g, int mode, boolean multiline, int maxLen, boolean setText,
            String text, int selStart, int selEnd, boolean raise) {
        gen = g;
        final Editor e = editor(activity);
        boolean restart = false;
        e.suppress++;
        try {
            if (e.mode != mode || e.multiline != multiline) {
                e.configure(mode, multiline);
                restart = true;
            }
            e.maxLen = maxLen;
            if (setText && mode != RAW) {
                if (!e.getText().toString().equals(text)) {
                    e.setText(text);
                    restart = true;
                }
                int len = e.getText().length();
                int a = Math.max(0, Math.min(selStart, len));
                int b = Math.max(0, Math.min(selEnd, len));
                Editable editable = e.getText();
                if (Selection.getSelectionStart(editable) != a || Selection.getSelectionEnd(editable) != b) {
                    e.setSelection(a, b);
                }
            }
        } finally {
            e.suppress--;
        }
        if (!e.isFocused()) {
            e.setFocusable(true);
            e.setFocusableInTouchMode(true);
            e.requestFocus();
        }
        if (restart) {
            imm(activity).restartInput(e);
        }
        if (!raise) {
            return;
        }
        final int hidesAtPost = hides;
        e.post(() -> {
            try {
                if (hides != hidesAtPost || !e.isFocused()) {
                    return;
                }
                boolean shown = imm(activity).showSoftInput(e, 0);
                if (!shown && Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = e.getWindowInsetsController();
                    if (controller != null) {
                        controller.show(WindowInsets.Type.ime());
                    }
                }
                e.postDelayed(() -> {
                    try {
                        if (hides == hidesAtPost) {
                            Immersive.install(activity);
                        }
                    } catch (Throwable ignored) {
                    }
                }, 400);
            } catch (Throwable t) {
                enqueue("X" + t);
            }
        });
    }

    private static void hideOnUi(Activity activity, int g) {
        gen = g;
        hides++;
        Editor e = view;
        if (e == null || owner != activity) {
            return;
        }
        imm(activity).hideSoftInputFromWindow(e.getWindowToken(), 0);
        View content = ((ViewGroup) activity.findViewById(android.R.id.content)).getChildAt(0);
        if (content != null && content != e) {
            content.setDefaultFocusHighlightEnabled(false);
            content.setFocusable(true);
            content.setFocusableInTouchMode(true);
            content.requestFocus();
        }
        e.setFocusableInTouchMode(false);
        e.setFocusable(false);
        e.clearFocus();
        Immersive.install(activity);
        final int at = hides;
        e.postDelayed(() -> {
            try {
                if (hides == at) {
                    Immersive.install(activity);
                }
            } catch (Throwable ignored) {
            }
        }, 400);
    }

    private static int codePoints(CharSequence s, int start, int end) {
        return Character.codePointCount(s, start, end);
    }

    private static final ActionMode.Callback NO_ACTION_MODE = new ActionMode.Callback() {
        @Override
        public boolean onCreateActionMode(ActionMode mode, Menu menu) {
            return false;
        }

        @Override
        public boolean onPrepareActionMode(ActionMode mode, Menu menu) {
            return false;
        }

        @Override
        public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
            return false;
        }

        @Override
        public void onDestroyActionMode(ActionMode mode) {
        }
    };

    private static final class Editor extends EditText {
        private boolean ready;
        int mode;
        boolean multiline;
        int maxLen;
        int suppress;

        Editor(Context context) {
            super(context);
            mode = -1;
            maxLen = Integer.MAX_VALUE;
            setBackground(null);
            setPadding(0, 0, 0, 0);
            setTextColor(Color.TRANSPARENT);
            setHighlightColor(Color.TRANSPARENT);
            setCursorVisible(false);
            setHorizontallyScrolling(true);
            if (Build.VERSION.SDK_INT >= 26) {
                setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
            }
            setSaveEnabled(false);
            setLongClickable(false);
            setCustomSelectionActionModeCallback(NO_ACTION_MODE);
            setCustomInsertionActionModeCallback(NO_ACTION_MODE);
            setFocusable(false);
            setFocusableInTouchMode(false);
            setFilters(new InputFilter[] {this::cap});
            addTextChangedListener(new TextWatcher() {
                @Override
                public void beforeTextChanged(CharSequence s, int start, int count, int after) {
                }

                @Override
                public void onTextChanged(CharSequence s, int start, int before, int count) {
                }

                @Override
                public void afterTextChanged(Editable s) {
                    report();
                }
            });
            setOnEditorActionListener((v, actionId, event) -> {
                if (mode != RAW) {
                    enqueue("A" + gen);
                }
                return true;
            });
            ready = true;
        }

        private CharSequence cap(CharSequence source, int start, int end, Spanned dest, int dstart, int dend) {
            int room = maxLen - (codePoints(dest, 0, dstart) + codePoints(dest, dend, dest.length()));
            if (codePoints(source, start, end) <= room) {
                return null;
            }
            if (room <= 0) {
                return "";
            }
            return source.subSequence(start, Character.offsetByCodePoints(source, start, room));
        }

        void configure(int mode, boolean multiline) {
            this.mode = mode;
            this.multiline = multiline;
            int type;
            if (mode == RAW) {
                type = InputType.TYPE_NULL;
            } else if (mode == PLAIN) {
                type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            } else {
                type = InputType.TYPE_CLASS_TEXT;
            }
            if (mode != RAW && multiline) {
                type |= InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            }
            setInputType(type);
            setImeOptions(imeOptions());
            setHorizontallyScrolling(true);
            if (mode == RAW) {
                setText("");
            }
        }

        private int imeOptions() {
            int options = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
            if (mode != RAW && !multiline) {
                options |= EditorInfo.IME_ACTION_DONE;
            }
            return options;
        }

        private void report() {
            if (!ready || suppress > 0 || mode == RAW) {
                return;
            }
            Editable text = getText();
            int start = Selection.getSelectionStart(text);
            int end = Selection.getSelectionEnd(text);
            enqueueEdit(gen, "E" + gen + " " + start + " " + end + "\n" + text);
        }

        @Override
        protected void onSelectionChanged(int selStart, int selEnd) {
            super.onSelectionChanged(selStart, selEnd);
            report();
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo outAttrs) {
            if (mode == RAW) {
                outAttrs.inputType = InputType.TYPE_NULL;
                outAttrs.imeOptions = imeOptions();
                return new RawConnection(this);
            }
            InputConnection base = super.onCreateInputConnection(outAttrs);
            if (base == null) {
                return null;
            }
            return new EditorConnection(base);
        }

        private final class EditorConnection extends InputConnectionWrapper {
            EditorConnection(InputConnection target) {
                super(target, true);
            }

            @Override
            public boolean sendKeyEvent(KeyEvent event) {
                int code = event.getKeyCode();
                boolean enter = (code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER)
                        && !multiline;
                String name = keyName(event);
                if (enter || name != null) {
                    if (event.getAction() == KeyEvent.ACTION_DOWN) {
                        enqueue(enter ? "A" + gen : "K" + gen + " " + name);
                    }
                    return true;
                }
                return Editor.this.dispatchKeyEvent(event);
            }
        }

        private static String keyName(KeyEvent event) {
            switch (event.getKeyCode()) {
                case KeyEvent.KEYCODE_DPAD_UP:
                    return "up";
                case KeyEvent.KEYCODE_DPAD_DOWN:
                    return "down";
                case KeyEvent.KEYCODE_PAGE_UP:
                    return "pgup";
                case KeyEvent.KEYCODE_PAGE_DOWN:
                    return "pgdn";
                case KeyEvent.KEYCODE_TAB:
                    return event.isShiftPressed() ? "stab" : "tab";
                case KeyEvent.KEYCODE_ESCAPE:
                    return "esc";
                default:
                    return null;
            }
        }

        private final class RawConnection extends BaseInputConnection {
            private String composing = "";

            RawConnection(View view) {
                super(view, false);
            }

            private void morph(String next) {
                String prev = composing;
                int common = 0;
                int limit = Math.min(prev.length(), next.length());
                while (common < limit) {
                    int a = prev.codePointAt(common);
                    if (a != next.codePointAt(common)) {
                        break;
                    }
                    common += Character.charCount(a);
                }
                int removed = prev.codePointCount(common, prev.length());
                for (int i = 0; i < removed; i++) {
                    enqueue("K" + gen + " bksp");
                }
                if (common < next.length()) {
                    enqueue("T" + gen + "\n" + next.substring(common));
                }
                composing = next;
            }

            @Override
            public boolean setComposingText(CharSequence text, int newCursorPosition) {
                morph(text == null ? "" : text.toString());
                return true;
            }

            @Override
            public boolean commitText(CharSequence text, int newCursorPosition) {
                morph(text == null ? "" : text.toString());
                composing = "";
                return true;
            }

            @Override
            public boolean finishComposingText() {
                composing = "";
                return true;
            }

            @Override
            public boolean deleteSurroundingText(int beforeLength, int afterLength) {
                for (int i = 0; i < beforeLength; i++) {
                    enqueue("K" + gen + " bksp");
                }
                for (int i = 0; i < afterLength; i++) {
                    enqueue("K" + gen + " del");
                }
                return true;
            }

            @Override
            public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
                return deleteSurroundingText(beforeLength, afterLength);
            }

            @Override
            public boolean sendKeyEvent(KeyEvent event) {
                if (event.getAction() == KeyEvent.ACTION_MULTIPLE) {
                    String chars = event.getCharacters();
                    if (chars != null) {
                        enqueue("T" + gen + "\n" + chars);
                        return true;
                    }
                }
                return super.sendKeyEvent(event);
            }
        }
    }
}
