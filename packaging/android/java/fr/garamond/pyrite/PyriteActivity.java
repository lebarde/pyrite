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
// Compiled by `cargo xtask android` (javac, then d8): see docs/android.md.
package fr.garamond.pyrite;

import android.app.NativeActivity;
import android.content.Context;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

public class PyriteActivity extends NativeActivity {
    /** Rust's (registered by it): the keyboard removed `before` just before the caret and
     *  `after` just after it, then wrote `text` there. */
    static native void typed(String before, String after, String text);

    private Field field;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        field = new Field(this);
        addContentView(field, new ViewGroup.LayoutParams(1, 1));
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

    /** The view the keyboard writes in: never seen (one pixel, drawn over by Rust). */
    static final class Field extends View {
        private Connection connection;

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
            info.inputType = InputType.TYPE_CLASS_TEXT
                    | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                    | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                    | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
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
                m.showSoftInput(this, 0);
            } else {
                m.hideSoftInputFromWindow(getWindowToken(), 0);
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
            boolean done = super.deleteSurroundingText(before, after);
            tell();
            return done;
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            mark();
            boolean done = super.deleteSurroundingTextInCodePoints(before, after);
            tell();
            return done;
        }
    }
}
