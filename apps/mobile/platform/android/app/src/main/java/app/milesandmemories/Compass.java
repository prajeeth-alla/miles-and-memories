package app.milesandmemories;

import android.app.Activity;
import android.hardware.GeomagneticField;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.location.Location;
import android.os.Handler;
import android.os.Looper;
import android.view.Surface;

/** Which way the phone points, while Rust wants to know. */
final class Compass implements SensorEventListener {
    private static final long PAUSE_NS = 100_000_000L;
    private static final double LEAST_CHANGE = 1.5;

    private final Activity activity;
    private final SensorManager manager;
    private final Sensor sensor;
    private final float[] rotation = new float[9];
    private final float[] turned = new float[9];
    private final float[] upright = new float[9];
    private final float[] angles = new float[3];
    /** From the magnetic north to the true one, here. */
    private volatile float declination;
    private long lastTime;
    private double last = Double.NaN;

    Compass(Activity activity) {
        this.activity = activity;
        manager = activity.getSystemService(SensorManager.class);
        sensor = manager.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR);
    }

    /** In degrees from north, clockwise. */
    private static native void pointsTo(double degrees);

    /** Whether the phone has one. */
    boolean follow(boolean on) {
        manager.unregisterListener(this);
        last = Double.NaN;
        return sensor != null
                && (!on || manager.registerListener(
                        this, sensor, SensorManager.SENSOR_DELAY_UI, new Handler(Looper.getMainLooper())));
    }

    void isAt(Location at) {
        declination = new GeomagneticField(
                        (float) at.getLatitude(), (float) at.getLongitude(), (float) at.getAltitude(), at.getTime())
                .getDeclination();
    }

    @Override
    public void onSensorChanged(SensorEvent event) {
        if (event.timestamp - lastTime < PAUSE_NS) {
            return;
        }
        SensorManager.getRotationMatrixFromVector(rotation, event.values);
        int x = SensorManager.AXIS_X;
        int y = SensorManager.AXIS_Y;
        switch (activity.getWindowManager().getDefaultDisplay().getRotation()) {
            case Surface.ROTATION_90:
                x = SensorManager.AXIS_Y;
                y = SensorManager.AXIS_MINUS_X;
                break;
            case Surface.ROTATION_180:
                x = SensorManager.AXIS_MINUS_X;
                y = SensorManager.AXIS_MINUS_Y;
                break;
            case Surface.ROTATION_270:
                x = SensorManager.AXIS_MINUS_Y;
                y = SensorManager.AXIS_X;
                break;
            default:
                break;
        }
        SensorManager.remapCoordinateSystem(rotation, x, y, turned);
        // Standing in a holder, its back says where it points, and not its top.
        boolean stands = turned[8] < 0.7f;
        if (stands) {
            SensorManager.remapCoordinateSystem(turned, SensorManager.AXIS_X, SensorManager.AXIS_Z, upright);
        }
        SensorManager.getOrientation(stands ? upright : turned, angles);
        double degrees = (Math.toDegrees(angles[0]) + declination + 360) % 360;
        double change = Math.abs((degrees - last + 540) % 360 - 180);
        if (change < LEAST_CHANGE) {
            return;
        }
        lastTime = event.timestamp;
        last = degrees;
        pointsTo(degrees);
    }

    @Override
    public void onAccuracyChanged(Sensor sensor, int accuracy) {}
}
