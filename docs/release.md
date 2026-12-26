# Releases and signing

## Once: the Android key

Make it on your own computer, and keep a copy and its passwords somewhere safe. **Whoever loses this key can't update the app; whoever has it can pretend to be us.** It never goes into the repository.

```sh
keytool -genkeypair -v -keystore release.keystore -alias miles-and-memories -keyalg RSA -keysize 4096 -validity 10000
base64 -w0 release.keystore    # the value of ANDROID_KEYSTORE_BASE64
```

On GitHub, under Settings → Environments, make `release`:

- Deployment branches and tags: only `main` and `v*`. Pull requests can't reach the secrets then.
- Required reviewers: yourself, if each signed build should wait for you.
- Secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`.

Until then, `main` builds an APK named `-unsigned`, which no phone installs, and a tag fails.

## Each release

1. Set `version` in `Cargo.toml`, and merge to `main`.
2. `git tag v0.1.0 && git push origin v0.1.0`

The workflow checks that the tag fits the version and is on `main`, runs all checks, signs the APK and AAB, and only then publishes them with notes and checksums.

## Branches

`develop` collects `feature/*` and `fix/*`. `release/*` prepares `main`. Protect `main` with the checks `format`, `lint`, `test`, `dependencies` and `secrets`.

## iOS

The workflow builds an unsigned app and starts it in a simulator. An iPhone needs the Apple Developer Program; its certificate and profile will go into the same environment.

## Server

`backend/api/Dockerfile` makes the image, and CI starts it. `deploy/` runs it on one machine: [how](deploy.md). **Nothing is hosted yet.** Development, staging and production will be separate environments with their own secrets, and production will need an approval.
