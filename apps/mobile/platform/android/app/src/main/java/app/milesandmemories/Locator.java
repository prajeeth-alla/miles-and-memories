package app.milesandmemories;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.location.LocationRequest;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import java.util.List;

/** Where the phone is, while Rust wants to know. All of it runs on the UI thread. */
final class Locator implements LocationListener {
    static final int PERMISSION = 3;

    // The same numbers are in android.rs.
    private static final int SEARCHING = 0;
    private static final int NOT_ALLOWED = 1;
    private static final int DENIED = 2;
    private static final int OFF = 3;

    private static final long INTERVAL_MS = 1_000;
    /** Slower than this, in metres a second, a direction of travel is a guess. */
    private static final float MOVING = 0.8f;
    /** A direction that may be off by more than this, in degrees, is a guess too. */
    private static final float SURE = 25f;
    private static final long RECENT_NS = 60_000_000_000L;
    private static final String[] PERMISSIONS = {
        Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION
    };

    private final Activity activity;
    private final LocationManager manager;
    private final Compass compass;

    Locator(Activity activity, Compass compass) {
        this.activity = activity;
        this.compass = compass;
        manager = activity.getSystemService(LocationManager.class);
    }

    /** Speed and direction are NaN where they aren't known. */
    private static native void located(double latitude, double longitude, float accuracy, float speed, float direction);

    private static native void stateChanged(int state);

    private boolean allowed() {
        for (String permission : PERMISSIONS) {
            if (activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) {
                return true;
            }
        }
        return false;
    }

    void follow(boolean ask) {
        if (allowed()) {
            start();
        } else if (ask) {
            activity.requestPermissions(PERMISSIONS, PERMISSION);
        } else {
            stateChanged(NOT_ALLOWED);
        }
    }

    void answered() {
        if (allowed()) {
            start();
        } else {
            stateChanged(DENIED);
        }
    }

    void stop() {
        manager.removeUpdates(this);
    }

    private void start() {
        stop();
        List<String> known = manager.getAllProviders();
        boolean fused = Build.VERSION.SDK_INT >= 31 && known.contains(LocationManager.FUSED_PROVIDER);
        String[] wanted = fused
                ? new String[] {LocationManager.FUSED_PROVIDER}
                : new String[] {LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER};
        boolean on = false;
        try {
            for (String provider : wanted) {
                if (!known.contains(provider)) {
                    continue;
                }
                // Also while it is off: it tells when it is turned on.
                if (fused) {
                    // Without this it leaves the GPS off, and finds nothing where there is no network.
                    LocationRequest request = new LocationRequest.Builder(INTERVAL_MS)
                            .setQuality(LocationRequest.QUALITY_HIGH_ACCURACY)
                            .build();
                    manager.requestLocationUpdates(provider, request, activity.getMainExecutor(), this);
                } else {
                    manager.requestLocationUpdates(provider, INTERVAL_MS, 0, this, Looper.getMainLooper());
                }
                on |= manager.isProviderEnabled(provider);
            }
            stateChanged(on ? SEARCHING : OFF);
            for (String provider : wanted) {
                Location last = known.contains(provider) ? manager.getLastKnownLocation(provider) : null;
                if (on && last != null && SystemClock.elapsedRealtimeNanos() - last.getElapsedRealtimeNanos() < RECENT_NS) {
                    onLocationChanged(last);
                }
            }
        } catch (SecurityException error) {
            // Taken back between the question and here.
            stateChanged(NOT_ALLOWED);
        }
    }

    void openSettings(boolean permission) {
        Intent intent = permission
                ? new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.getPackageName(), null))
                : new Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS);
        activity.startActivity(intent);
    }

    @Override
    public void onLocationChanged(Location at) {
        compass.isAt(at);
        float speed = at.hasSpeed() ? at.getSpeed() : Float.NaN;
        boolean sure = !at.hasBearingAccuracy() || at.getBearingAccuracyDegrees() <= SURE;
        boolean moving = at.hasBearing() && sure && speed > MOVING;
        located(
                at.getLatitude(),
                at.getLongitude(),
                at.hasAccuracy() ? at.getAccuracy() : 0,
                speed,
                moving ? at.getBearing() : Float.NaN);
    }

    @Override
    public void onProviderEnabled(String provider) {
        stateChanged(SEARCHING);
    }

    @Override
    public void onProviderDisabled(String provider) {
        if (!manager.isProviderEnabled(LocationManager.GPS_PROVIDER)
                && !manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) {
            stateChanged(OFF);
        }
    }

    /** Android 8 to 10 call it, and it has no default there. */
    @Override
    public void onStatusChanged(String provider, int status, Bundle extras) {}
}
