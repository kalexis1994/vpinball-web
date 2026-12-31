package org.vpinball.mobile;

import android.text.Editable;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.view.MotionEvent;
import android.view.SurfaceView;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import org.json.JSONArray;

// The surface is also the IME target. Search results are drawn by Rust.
final class PlayerSurface extends SurfaceView {
    private final MainActivity host;
    private final SpannableStringBuilder query = new SpannableStringBuilder();
    private boolean editing;

    PlayerSurface(MainActivity host) {
        super(host);
        this.host = host;
        setFocusableInTouchMode(true);
        getHolder().addCallback(host);
    }

    float density() {
        return getResources().getDisplayMetrics().density;
    }

    void edit(String value) {
        editing = true;
        query.replace(0, query.length(), value);
        android.text.Selection.setSelection(query, query.length());
        requestFocus();
        InputMethodManager keyboard = getContext().getSystemService(InputMethodManager.class);
        keyboard.restartInput(this);
        keyboard.showSoftInput(this, 0);
    }

    private void finishEditing() {
        editing = false;
        getContext().getSystemService(InputMethodManager.class).hideSoftInputFromWindow(getWindowToken(), 0);
    }

    @Override public boolean onCheckIsTextEditor() { return editing; }

    @Override public InputConnection onCreateInputConnection(EditorInfo info) {
        if (!editing) return null;
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        info.initialSelStart = info.initialSelEnd = query.length();
        return new BaseInputConnection(this, true) {
            @Override public Editable getEditable() { return query; }
            @Override public boolean performEditorAction(int action) {
                finishEditing();
                return true;
            }
            @Override public boolean endBatchEdit() {
                host.search(query.toString());
                return super.endBatchEdit();
            }
            @Override public boolean commitText(CharSequence text, int position) {
                boolean result = super.commitText(text, position);
                host.search(query.toString());
                return result;
            }
            @Override public boolean deleteSurroundingText(int before, int after) {
                boolean result = super.deleteSurroundingText(before, after);
                host.search(query.toString());
                return result;
            }
        };
    }

    @Override public boolean onTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        boolean all = action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_CANCEL;
        String kind;
        switch (action) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN:
                if (editing) finishEditing();
                kind = "down";
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP: kind = "up"; break;
            case MotionEvent.ACTION_MOVE: kind = "move"; break;
            case MotionEvent.ACTION_CANCEL: kind = "cancel"; break;
            default: return false;
        }
        for (int i = 0; i < event.getPointerCount(); i++) {
            if (!all && i != event.getActionIndex()) continue;
            host.send("pointer", new JSONArray().put(kind).put(event.getPointerId(i))
                .put(Float.valueOf(event.getX(i) / density())).put(Float.valueOf(event.getY(i) / density())).toString());
        }
        return true;
    }
}
