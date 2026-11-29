package com.torchclient.game;

import android.app.Activity;
import android.view.View;

public final class Mouse {
    private static volatile boolean wanted;
    private static boolean listening;

    public static void capture(final Activity activity, final boolean on) {
        wanted = on;
        activity.runOnUiThread(() -> {
            final View view = activity.getWindow().getDecorView();
            if (!listening) {
                listening = true;
                view.getViewTreeObserver().addOnWindowFocusChangeListener(focused -> {
                    if (focused && wanted) {
                        view.requestPointerCapture();
                    }
                });
            }
            if (wanted) {
                view.requestPointerCapture();
            } else {
                view.releasePointerCapture();
            }
        });
    }
}
