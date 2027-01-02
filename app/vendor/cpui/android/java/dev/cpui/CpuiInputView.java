package dev.cpui;

import android.content.Context;
import android.text.InputType;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * An invisible input view: it takes focus while a CPUI text input has it, and gives the input
 * method its connection.
 */
final class CpuiInputView extends View {
    final InputMethodManager imm;
    /** The current editor session, or zero while no input has focus. */
    int editor;
    private boolean password;
    private boolean multiline;
    CpuiInputConnection connection;

    CpuiInputView(Context context) {
        super(context);
        imm = context.getSystemService(InputMethodManager.class);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return editor != 0;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        if (editor == 0) {
            return null;
        }
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        if (password) {
            info.inputType |= InputType.TYPE_TEXT_VARIATION_PASSWORD;
        }
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        if (multiline) {
            info.inputType |= InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            info.imeOptions |= EditorInfo.IME_ACTION_NONE | EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        } else {
            info.imeOptions |= EditorInfo.IME_ACTION_DONE;
        }
        info.initialSelStart = 0;
        info.initialSelEnd = 0;
        connection = new CpuiInputConnection(this);
        return connection;
    }

    /** Called when the focused editor or its type changes. */
    void setEditor(int editor, boolean password, boolean multiline) {
        if (this.editor == editor) {
            return;
        }
        connection = null;
        this.editor = editor;
        this.password = password;
        this.multiline = multiline;
        if (editor != 0) {
            requestFocus();
        } else {
            imm.hideSoftInputFromWindow(getWindowToken(), 0);
        }
        imm.restartInput(this);
        if (editor != 0) {
            imm.showSoftInput(this, 0);
        }
    }
}
