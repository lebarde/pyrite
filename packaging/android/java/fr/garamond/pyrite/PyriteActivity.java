// Pyrite's activity: Android's NativeActivity (the window, the touches and keys, all drawn and
// read by Rust), and the one thing it lacks: a text field for the soft keyboard. Without one,
// a keyboard sends each letter as a key; a word written at once (gliding over Gboard, a
// suggestion picked, dictation) is lost on its way to Rust (owner's bug, 2026-11-26).
//
// So an invisible view takes the keyboard: the keyboard writes in its own small text, and each
// change made to that text goes to Rust as the editor's keys (what was removed before and after
// the caret, what was written), through `typed`, which Rust registers. The text is forgotten
// when the caret moves elsewhere (a touch), so the keyboard never acts on a stale copy.
//
// It also lists the apps that act on a selected text (Translate…), as Android's own text bar
// offers them, and hands them the selection; what they give back replaces it.
//
// Compiled by `cargo xtask android` (javac, then d8): see docs/android.md.
package fr.garamond.pyrite;

import android.app.NativeActivity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.os.Bundle;
import android.provider.Settings;
import android.text.Editable;
import android.text.InputType;
import android.text.TextUtils;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodInfo;
import android.view.inputmethod.InputMethodManager;
import java.util.ArrayList;
import java.util.List;

public class PyriteActivity extends NativeActivity {
    /** Rust's (registered by it): the keyboard removed `before` just before the caret and
     *  `after` just after it, then wrote `text` there. */
    static native void typed(String before, String after, String text);

    /** Rust's: the text before the note's caret, which the keyboard takes its capitals from; null
     *  when the window draws no note's caret (a search field's keyboard keeps its own). */
    static native String caretBefore();

    /** A request to an app acting on a text (`processText`), told apart from others. */
    private static final int PROCESS_TEXT = 1;

    private Field field;
    /** The apps acting on a text, in the order `textApps` named them. */
    private final List<ResolveInfo> textApps = new ArrayList<>();

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        field = new Field(this);
        addContentView(field, new ViewGroup.LayoutParams(1, 1));
    }

    /**
     * The activity destroyed (Android trims a task left in the background for hours, or ends
     * an activity gone idle): the process ends with it, so that the next launch starts a new
     * one. NativeActivity's own onDestroy waits for `android_main` to return, and it never
     * does: winit keeps its event loop when the activity goes, and makes one per process,
     * never a second. The process stayed, and the next activity in it showed the splash screen
     * forever (owner's bug, 2026-12-16; seen on the Pixel: « Activity destroy timeout », then a
     * new activity in the same process, on the splash screen). So the process ends before `super.onDestroy()`. The note is already
     * saved: Android takes the window away before it destroys the activity, and Rust saves
     * when its window goes (`Mobile::save`, eframe's suspend). A configuration change doesn't
     * destroy the activity: the manifest handles them all in place.
     */
    @Override
    protected void onDestroy() {
        android.os.Process.killProcess(android.os.Process.myPid());
        super.onDestroy();
    }

    /** From Rust, on any thread: show or hide the soft keyboard. */
    public void keyboard(final boolean show) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                field.keyboard(show);
            }
        });
    }

    /** From Rust, on any thread: the caret moved elsewhere; the keyboard starts afresh. */
    public void forget() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                field.forget();
            }
        });
    }

    /** From Rust, on any thread: the text the window asks for is raw (a terminal's, or a
     *  password's): no capitals, corrections or suggestions. The keyboard forgets its text and
     *  starts afresh with the new kind. */
    public void rawText(final boolean raw) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                field.raw(raw);
            }
        });
    }

    /** From Rust, on any thread: Android's list of keyboards opens, to pick the one that types
     *  (a keyboard made for terminals is picked there; an app can't pick it alone). */
    public void chooseKeyboard() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                InputMethodManager m = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                if (m != null) {
                    m.showInputMethodPicker();
                }
            }
        });
    }

    /** From Rust: the packages of the keyboards turned on in the system's settings. */
    public String[] keyboards() {
        InputMethodManager m = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (m == null) {
            return new String[0];
        }
        List<InputMethodInfo> enabled = m.getEnabledInputMethodList();
        String[] packages = new String[enabled.size()];
        for (int i = 0; i < packages.length; i++) {
            packages[i] = enabled.get(i).getPackageName();
        }
        return packages;
    }

    /** From Rust: the package of the keyboard that types now, or an empty string when unknown. */
    public String keyboardInUse() {
        try {
            String id = Settings.Secure.getString(getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD);
            ComponentName component = ComponentName.unflattenFromString(id);
            return component == null ? "" : component.getPackageName();
        } catch (RuntimeException e) {
            return "";
        }
    }

    /** From Rust: the names of the apps that act on a selected text (Translate…), as Android's
     *  text bar lists them. */
    public String[] textApps() {
        Intent intent = new Intent(Intent.ACTION_PROCESS_TEXT).setType("text/plain");
        PackageManager manager = getPackageManager();
        textApps.clear();
        textApps.addAll(manager.queryIntentActivities(intent, 0));
        String[] names = new String[textApps.size()];
        for (int i = 0; i < names.length; i++) {
            names[i] = textApps.get(i).loadLabel(manager).toString();
        }
        return names;
    }

    /** From Rust: hand `text` to the app `app` of `textApps`; when `readOnly` is false, the
     *  text it gives back replaces the selection (`onActivityResult`). */
    public void processText(final int app, final String text, final boolean readOnly) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (app < 0 || app >= textApps.size()) {
                    return;
                }
                ResolveInfo info = textApps.get(app);
                Intent intent = new Intent(Intent.ACTION_PROCESS_TEXT)
                        .setType("text/plain")
                        .setComponent(new ComponentName(info.activityInfo.packageName, info.activityInfo.name))
                        .putExtra(Intent.EXTRA_PROCESS_TEXT, text)
                        .putExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, readOnly);
                try {
                    startActivityForResult(intent, PROCESS_TEXT);
                } catch (RuntimeException e) {
                    // Gone since it was listed, or refusing: nothing happens, as in Android's bar.
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PROCESS_TEXT || result != RESULT_OK || data == null) {
            return;
        }
        CharSequence back = data.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT);
        if (back != null) {
            // Typed over the selection, which is still there.
            field.forget();
            typed("", "", back.toString());
        }
    }

    /** The view the keyboard writes in: never seen (one pixel, drawn over by Rust). */
    static final class Field extends View {
        private Connection connection;
        /** Whether the text is raw (a terminal's, a password's): see `rawText`. */
        private boolean raw;

        Field(Context context) {
            super(context);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo info) {
            if (raw) {
                // A command typed as it is: no capital, no correction, no suggestion. Enter still
                // sends a line (the keyboard's Enter is "\n", as before).
                info.inputType = InputType.TYPE_CLASS_TEXT
                        | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                        | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                        | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            } else {
                info.inputType = InputType.TYPE_CLASS_TEXT
                        | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                        | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                        | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
            }
            info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN
                    | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    | EditorInfo.IME_ACTION_NONE;
            info.initialSelStart = 0;
            info.initialSelEnd = 0;
            connection = new Connection(this);
            return connection;
        }

        private InputMethodManager manager() {
            return (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
        }

        void keyboard(boolean show) {
            InputMethodManager m = manager();
            if (m == null) {
                return;
            }
            if (show) {
                requestFocus();
                // After the system's Back hid the keyboard, the field is no longer served: a
                // show is ignored ("is not served") until the input restarts.
                m.restartInput(this);
                m.showSoftInput(this, 0);
            } else {
                m.hideSoftInputFromWindow(getWindowToken(), 0);
            }
        }

        /** The kind of text asked for: told again, the keyboard restarts with it. */
        void raw(boolean raw) {
            if (this.raw != raw) {
                this.raw = raw;
                forget();
            }
        }

        void forget() {
            if (connection != null) {
                connection.forget();
            }
            InputMethodManager m = manager();
            if (m != null) {
                m.restartInput(this);
            }
        }
    }

    /** The keyboard's side: Android's own text bookkeeping, each change told to Rust. */
    static final class Connection extends BaseInputConnection {
        private final Editable text = Editable.Factory.getInstance().newEditable("");
        /** The text and the caret before a change. */
        private String was = "";
        private int caretWas = 0;

        Connection(View view) {
            super(view, true);
        }

        @Override
        public Editable getEditable() {
            return text;
        }

        void forget() {
            removeComposingSpans(text);
            text.clear();
        }

        private void mark() {
            was = text.toString();
            caretWas = Math.max(0, getSelectionEnd(text));
        }

        /** What changed since `mark`, told as keys: the part removed on each side of the
         *  caret, and what replaced it. */
        private void tell() {
            String now = text.toString();
            int start = 0;
            int max = Math.min(was.length(), now.length());
            while (start < max && was.charAt(start) == now.charAt(start)) {
                start++;
            }
            int end = 0;
            while (end < max - start
                    && was.charAt(was.length() - 1 - end) == now.charAt(now.length() - 1 - end)) {
                end++;
            }
            // Not inside a surrogate pair.
            if (start > 0 && Character.isHighSurrogate(was.charAt(start - 1))) {
                start--;
            }
            if (end > 0 && Character.isLowSurrogate(was.charAt(was.length() - end))) {
                end--;
            }
            int removedEnd = was.length() - end;
            if (start == removedEnd && start == now.length() - end) {
                return;
            }
            int caret = Math.min(Math.max(caretWas, start), removedEnd);
            typed(was.substring(start, caret), was.substring(caret, removedEnd),
                    now.substring(start, now.length() - end));
        }

        private static int getSelectionEnd(Editable e) {
            return android.text.Selection.getSelectionEnd(e);
        }

        /** The most keys sent for one deletion the copy doesn't hold: a keyboard never asks for
         *  more than a few words back, and this keeps a wild request from flooding Rust. */
        private static final int MAX_MISSING = 1000;

        /** A deletion asked beyond the copy's text (after a touch, the copy is empty, yet the
         *  keyboard's ⌫ removes the word before the caret) is in the note only: `before` and
         *  `after` characters past the caret go to Rust as Backspace and Delete, before the copy's
         *  own change. The copy stays the text since its last forgetting, as before. */
        private void missing(int before, int after) {
            int b = Math.min(MAX_MISSING, Math.max(0, before));
            int a = Math.min(MAX_MISSING, Math.max(0, after));
            if (b > 0 || a > 0) {
                typed(placeholder(b), placeholder(a), "");
            }
        }

        /** `count` characters: Rust counts them, the text itself isn't used. */
        private static String placeholder(int count) {
            StringBuilder s = new StringBuilder(count);
            for (int i = 0; i < count; i++) {
                s.append(' ');
            }
            return s.toString();
        }

        /** The note's words before the caret, which Android's copy doesn't hold after a touch: the
         *  keyboard reads them for its capitals (the first letter after « lien » came out a capital
         *  when it read nothing). */
        @Override
        public CharSequence getTextBeforeCursor(int n, int flags) {
            String before = caretBefore();
            if (before == null || n < 0) {
                return super.getTextBeforeCursor(n, flags);
            }
            return before.substring(Math.max(0, before.length() - n));
        }

        /** The capitals at the caret, from the same words. */
        @Override
        public int getCursorCapsMode(int reqModes) {
            String before = caretBefore();
            if (before == null) {
                return super.getCursorCapsMode(reqModes);
            }
            return TextUtils.getCapsMode(before, before.length(), reqModes);
        }

        @Override
        public boolean commitText(CharSequence t, int caret) {
            mark();
            boolean done = super.commitText(t, caret);
            tell();
            return done;
        }

        @Override
        public boolean setComposingText(CharSequence t, int caret) {
            mark();
            boolean done = super.setComposingText(t, caret);
            tell();
            return done;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            mark();
            missing(before - caretWas, after - (was.length() - caretWas));
            boolean done = super.deleteSurroundingText(before, after);
            tell();
            return done;
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            mark();
            // Rust counts keys by code point, as the request does.
            missing(before - Character.codePointCount(was, 0, caretWas),
                    after - Character.codePointCount(was, caretWas, was.length()));
            boolean done = super.deleteSurroundingTextInCodePoints(before, after);
            tell();
            return done;
        }
    }
}
