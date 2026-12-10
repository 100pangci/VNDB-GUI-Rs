package dev.cpui;

import android.text.Editable;
import android.text.Selection;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;

/**
 * 输入法的连接：组字中的文字作为 CPUI 的预编辑文字，组字结束的文字提交给 CPUI 后清空缓冲区。
 * 缓冲区为空时要求删除光标前的文字，转为退格。
 */
final class CpuiInputConnection extends BaseInputConnection {
    private static final int COMMIT = 0;
    private static final int PREEDIT = 1;
    private static final int BACKSPACE = 2;
    private static final int ENTER = 3;
    /** 文字是 CPUI 的键名，例如 `left`。 */
    private static final int KEY = 4;

    private final CpuiInputView view;
    private int batch;
    private String preedit = "";

    /** 把一个文字输入事件交给 CPUI；由 CPUI 在加载时注册。 */
    private static native void textEvent(int kind, String text);

    CpuiInputConnection(CpuiInputView view) {
        super(view, true);
        this.view = view;
    }

    /** 清空缓冲区和组字状态，不通知 CPUI。 */
    void reset() {
        getEditable().clear();
        preedit = "";
        batch = 0;
    }

    @Override
    public boolean beginBatchEdit() {
        batch++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batch > 0 && --batch == 0) {
            sync();
        }
        return batch > 0;
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        return changed(super.setComposingText(text, newCursorPosition));
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        return changed(super.setComposingRegion(start, end));
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        return changed(super.commitText(text, newCursorPosition));
    }

    @Override
    public boolean finishComposingText() {
        return changed(super.finishComposingText());
    }

    @Override
    public boolean setSelection(int start, int end) {
        return changed(super.setSelection(start, end));
    }

    @Override
    public boolean deleteSurroundingText(int beforeLength, int afterLength) {
        int missing = beforeLength - Math.max(Selection.getSelectionStart(getEditable()), 0);
        boolean done = changed(super.deleteSurroundingText(beforeLength, afterLength));
        backspace(missing);
        return done;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
        Editable text = getEditable();
        int end = Math.max(Selection.getSelectionStart(text), 0);
        int missing = beforeLength - Character.codePointCount(text, 0, end);
        boolean done = changed(super.deleteSurroundingTextInCodePoints(beforeLength, afterLength));
        backspace(missing);
        return done;
    }

    @Override
    public boolean performEditorAction(int action) {
        sync();
        send(ENTER, "");
        return true;
    }

    /**
     * 输入法用按键事件发来的键：回车和退格同 {@link #performEditorAction} 和
     * {@link #deleteSurroundingText}；方向键等编辑键和带字符的键（如数字）先结束组字，再分别交给
     * CPUI、作为文字提交，就像在文本框里按下它们。处理了的键连同它的抬起一起消费，其余照旧，
     * 包括按住 Ctrl 或 Meta 的组合键。
     */
    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        String name = keyName(code);
        int c = event.getUnicodeChar(event.getMetaState());
        boolean command = event.isCtrlPressed() || event.isMetaPressed();
        boolean character = c != 0 && (c & KeyCharacterMap.COMBINING_ACCENT) == 0 && !command;
        boolean enter = code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER;
        if (!enter && code != KeyEvent.KEYCODE_DEL && name == null && !character) {
            return super.sendKeyEvent(event);
        }
        if (event.getAction() != KeyEvent.ACTION_DOWN) {
            return true;
        }
        if (enter) {
            sync();
            send(ENTER, "");
        } else if (code == KeyEvent.KEYCODE_DEL) {
            deleteSurroundingText(1, 0);
        } else if (name != null) {
            finishComposingText();
            send(KEY, name);
        } else {
            finishComposingText();
            commitText(new String(Character.toChars(c)), 1);
        }
        return true;
    }

    /** CPUI 的键名，不是编辑键时为 null。 */
    private static String keyName(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_DPAD_LEFT:
                return "left";
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                return "right";
            case KeyEvent.KEYCODE_DPAD_UP:
                return "up";
            case KeyEvent.KEYCODE_DPAD_DOWN:
                return "down";
            case KeyEvent.KEYCODE_MOVE_HOME:
                return "home";
            case KeyEvent.KEYCODE_MOVE_END:
                return "end";
            case KeyEvent.KEYCODE_PAGE_UP:
                return "pageup";
            case KeyEvent.KEYCODE_PAGE_DOWN:
                return "pagedown";
            case KeyEvent.KEYCODE_FORWARD_DEL:
                return "delete";
            case KeyEvent.KEYCODE_TAB:
                return "tab";
            default:
                return null;
        }
    }

    @Override
    public void closeConnection() {
        super.closeConnection();
        sync();
    }

    /** 不在批量编辑中时同步缓冲区，并原样返回 `result`。 */
    private boolean changed(boolean result) {
        if (batch == 0) {
            sync();
        }
        return result;
    }

    /** 缓冲区光标前缺少的 `count` 个字符转为退格。 */
    private void backspace(int count) {
        for (int i = 0; i < count; i++) {
            send(BACKSPACE, "");
        }
    }

    /** 提交组字区间以外的文字并从缓冲区删去，组字中的文字作为预编辑文字，再把新状态告诉输入法。 */
    private void sync() {
        Editable text = getEditable();
        int start = getComposingSpanStart(text);
        int end = getComposingSpanEnd(text);
        String composing = "";
        if (start >= 0 && end > start) {
            composing = text.subSequence(start, end).toString();
            if (start > 0) {
                send(COMMIT, text.subSequence(0, start).toString());
                text.delete(0, start);
            }
        } else if (text.length() > 0) {
            send(COMMIT, text.toString());
            text.clear();
            Selection.setSelection(text, 0);
        }
        if (!composing.equals(preedit)) {
            preedit = composing;
            send(PREEDIT, composing);
        }
        view.imm.updateSelection(
                view,
                Selection.getSelectionStart(text),
                Selection.getSelectionEnd(text),
                getComposingSpanStart(text),
                getComposingSpanEnd(text));
    }

    private void send(int kind, String text) {
        if (view.active) {
            textEvent(kind, text);
        }
    }
}
