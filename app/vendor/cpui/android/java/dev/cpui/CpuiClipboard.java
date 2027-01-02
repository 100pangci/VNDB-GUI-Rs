package dev.cpui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentProvider;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.UUID;

/** Shares one private PNG with clipboard readers through Android's temporary URI grants. */
public final class CpuiClipboard extends ContentProvider {
    private static final String PNG = "image/png";
    private static final int MAX_BYTES = 16 * 1024 * 1024;
    private static final int MAX_PIXELS = 16 * 1024 * 1024;
    private static final String FILE_NAME = "[0-9a-f-]{36}\\.png";

    private static String authority(Context context) {
        return context.getPackageName() + ".cpui.clipboard";
    }

    private static File directory(Context context) {
        return new File(context.getCacheDir(), "cpui-clipboard");
    }

    public static synchronized void copy(Context context, byte[] png) throws IOException {
        File dir = directory(context);
        if (!dir.isDirectory() && !dir.mkdir()) {
            return;
        }
        File file = new File(dir, UUID.randomUUID() + ".png");
        Uri uri = new Uri.Builder().scheme("content").authority(authority(context))
                .appendPath(file.getName()).build();
        boolean published = false;
        try {
            try (FileOutputStream out = new FileOutputStream(file)) {
                out.write(png);
            }
            // Without the manifest entry leave the existing clipboard intact.
            if (!PNG.equals(context.getContentResolver().getType(uri))) {
                return;
            }
            ClipData clip = new ClipData("Image", new String[]{PNG}, new ClipData.Item(uri));
            context.getSystemService(ClipboardManager.class).setPrimaryClip(clip);
            published = true;
        } finally {
            if (!published) {
                file.delete();
            }
        }
        // Replacing the clipboard revokes the previous grant. Never reuse a granted URI.
        File[] older = dir.listFiles();
        if (older != null) {
            for (File old : older) {
                if (!old.equals(file) && old.getName().matches(FILE_NAME)) {
                    old.delete();
                }
            }
        }
    }

    public static byte[][] read(Context context) throws IOException {
        ClipData clip = context.getSystemService(ClipboardManager.class).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return null;
        }
        Uri uri = clip.getItemAt(0).getUri();
        if (uri == null || !"content".equals(uri.getScheme())) {
            return null;
        }
        ContentResolver resolver = context.getContentResolver();
        String type = resolver.getType(uri);
        if (type == null || !type.startsWith("image/")) {
            return null;
        }
        byte[] data;
        try (InputStream in = resolver.openInputStream(uri)) {
            if (in == null) {
                return null;
            }
            data = readBytes(in);
        }
        if (data == null) {
            return null;
        }
        // Preserve PNG bytes, including transparency. Bound the decoded bitmap before allocating.
        BitmapFactory.Options info = new BitmapFactory.Options();
        info.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(data, 0, data.length, info);
        if (info.outWidth <= 0 || info.outHeight <= 0
                || (long) info.outWidth * info.outHeight > MAX_PIXELS) {
            return null;
        }
        if (PNG.equals(info.outMimeType)) {
            return new byte[][]{data};
        }
        Bitmap bitmap = BitmapFactory.decodeByteArray(data, 0, data.length);
        if (bitmap == null) {
            return null;
        }
        try {
            Png out = new Png();
            return bitmap.compress(Bitmap.CompressFormat.PNG, 100, out) ? out.blocks() : null;
        } finally {
            bitmap.recycle();
        }
    }

    // Local files usually report the exact length. Pipes need not report a length at all.
    private static byte[] readBytes(InputStream in) throws IOException {
        int length = in.available();
        if (length > MAX_BYTES) {
            return null;
        }
        byte[] bytes = new byte[length > 0 ? length : 16384];
        int used = 0;
        while (true) {
            if (used == bytes.length) {
                int next = in.read();
                if (next < 0) {
                    return bytes;
                }
                if (used == MAX_BYTES) {
                    return null;
                }
                bytes = Arrays.copyOf(bytes, Math.min(MAX_BYTES, Math.max(16384, used * 2)));
                bytes[used++] = (byte) next;
            }
            int read = in.read(bytes, used, bytes.length - used);
            if (read < 0) {
                return Arrays.copyOf(bytes, used);
            }
            used += read;
        }
    }

    // A camera image can expand to tens of MiB. Keep full blocks instead of growing a
    // contiguous array and making another complete copy while the bitmap is still live.
    private static final class Png extends OutputStream {
        private static final int BLOCK = 65536;
        private final ArrayList<byte[]> blocks = new ArrayList<>();
        private byte[] current;
        private int used = BLOCK;

        @Override
        public void write(byte[] bytes, int offset, int count) {
            while (count > 0) {
                if (used == BLOCK) {
                    current = new byte[BLOCK];
                    blocks.add(current);
                    used = 0;
                }
                int n = Math.min(count, BLOCK - used);
                System.arraycopy(bytes, offset, current, used, n);
                used += n;
                offset += n;
                count -= n;
            }
        }

        @Override
        public void write(int value) {
            write(new byte[]{(byte) value}, 0, 1);
        }

        byte[][] blocks() {
            if (used < BLOCK) {
                blocks.set(blocks.size() - 1, Arrays.copyOf(current, used));
            }
            return blocks.toArray(new byte[0][]);
        }
    }

    private File file(Uri uri) {
        String name = uri.getLastPathSegment();
        if (!authority(getContext()).equals(uri.getAuthority()) || name == null
                || uri.getPathSegments().size() != 1 || !name.matches(FILE_NAME)) {
            return null;
        }
        File file = new File(directory(getContext()), name);
        return file.isFile() ? file : null;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return file(uri) == null ? null : PNG;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File file = file(uri);
        if (file == null || !"r".equals(mode)) {
            throw new FileNotFoundException();
        }
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String where, String[] args, String order) {
        File file = file(uri);
        if (file == null) {
            return null;
        }
        if (projection == null) {
            projection = new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        }
        MatrixCursor cursor = new MatrixCursor(projection, 1);
        MatrixCursor.RowBuilder row = cursor.newRow();
        for (String column : projection) {
            if (OpenableColumns.DISPLAY_NAME.equals(column)) {
                row.add("image.png");
            } else if (OpenableColumns.SIZE.equals(column)) {
                row.add(file.length());
            } else {
                row.add(null);
            }
        }
        return cursor;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int update(Uri uri, ContentValues values, String where, String[] args) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int delete(Uri uri, String where, String[] args) {
        throw new UnsupportedOperationException();
    }
}
