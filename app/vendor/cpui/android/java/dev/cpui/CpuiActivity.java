package dev.cpui;

import android.app.NativeActivity;
import android.content.Intent;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.window.OnBackInvokedDispatcher;

import java.util.ArrayDeque;
import java.util.function.BiConsumer;

/**
 * A {@link NativeActivity} that lets input methods compose text, such as pinyin, into CPUI text
 * inputs.
 *
 * <p>Declare it in the manifest in place of {@code android.app.NativeActivity}.
 */
public class CpuiActivity extends NativeActivity {
    private static final int LIGHT_BARS = 0x8 | 0x10;

    private CpuiInputView input;

    /** Whether a press of back goes to CPUI, which has a popup or dialog to close. */
    private volatile boolean backHandled;

    /** Sends a press of back to CPUI as Escape; registered by CPUI. */
    private static native void backEvent();

    /**
     * Sends the insets of the system bars, display cutout and keyboard in pixels; registered by
     * CPUI.
     */
    private static native void insetsChanged(int left, int top, int right, int bottom);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state == null) {
            notificationIntent(getIntent());
        }
        input = new CpuiInputView(this);
        addContentView(input, new ViewGroup.LayoutParams(1, 1));
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::onBackPressed);
        }
    }

    // Optional crates install these callbacks on the UI thread.
    static final int DOCUMENTS = 0x4350;
    static final int NOTIFICATIONS = 0x4351;
    static final String NOTIFICATION_TARGET = "dev.cpui.NotificationTarget";
    BiConsumer<Integer, Intent> documents;
    ArrayDeque<String> notificationKeys;
    Runnable notificationPermission;
    Runnable notificationResume;

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == DOCUMENTS && documents != null) {
            BiConsumer<Integer, Intent> receive = documents;
            documents = null;
            receive.accept(result, data);
        } else {
            super.onActivityResult(request, result, data);
        }
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        super.onRequestPermissionsResult(request, names, results);
        if (request == NOTIFICATIONS && notificationPermission != null) {
            notificationPermission.run();
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        notificationIntent(intent);
    }

    // A cold launch may precede the Rust notification center. Keep only the keys from
    // our private alias, in arrival order, and never replay the task's launch intent.
    private void notificationIntent(Intent intent) {
        if (intent == null || intent.getComponent() == null
                || !NOTIFICATION_TARGET.equals(intent.getComponent().getClassName())
                || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
                || intent.getData() == null) {
            return;
        }
        String key = intent.getData().getQueryParameter("key");
        if (key != null) {
            if (notificationKeys == null) {
                notificationKeys = new ArrayDeque<>();
            }
            notificationKeys.add(key);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (notificationResume != null) {
            notificationResume.run();
        }
    }

    @Override
    protected void onDestroy() {
        if (documents != null) {
            documents.accept(RESULT_FIRST_USER, null);
            documents = null;
        }
        if (notificationPermission != null) {
            notificationPermission.run();
        }
        super.onDestroy();
    }

    /** Starts text input and shows the keyboard, or stops it; called from native code. */
    public void setTextInput(int editor, boolean password, boolean multiline) {
        runOnUiThread(() -> input.setEditor(editor, password, multiline));
    }

    /** A tap on the same field reopens the keyboard without restarting composition. */
    public void showKeyboard() {
        runOnUiThread(() -> input.imm.showSoftInput(input, 0));
    }

    /** Light themes get dark system bar icons. Requires Android 11 (API 30). */
    public void setBarAppearance(boolean dark) {
        if (Build.VERSION.SDK_INT < 30) {
            return;
        }
        runOnUiThread(() -> {
            WindowInsetsController controller = getWindow().getInsetsController();
            if (controller == null) {
                return;
            }
            controller.setSystemBarsAppearance(dark ? 0 : LIGHT_BARS, LIGHT_BARS);
        });
    }

    /** Sends the insets now and whenever they change; called from native code. */
    public void watchInsets() {
        if (Build.VERSION.SDK_INT < 30) {
            return;
        }
        runOnUiThread(() -> {
            View decor = getWindow().getDecorView();
            decor.setOnApplyWindowInsetsListener((view, insets) -> {
                int types = WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout()
                        | WindowInsets.Type.ime();
                Insets edges = insets.getInsets(types);
                insetsChanged(edges.left, edges.top, edges.right, edges.bottom);
                return view.onApplyWindowInsets(insets);
            });
            decor.requestApplyInsets();
        });
    }

    /** Whether CPUI has a popup or dialog for Back to close. Called from the native thread. */
    public void setBackHandled(boolean on) {
        backHandled = on;
    }

    /** Keep a root activity's event loop alive. winit can create only one per process. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (backHandled) {
            backEvent();
        } else if (!moveTaskToBack(false)) {
            super.onBackPressed();
        }
    }
}
