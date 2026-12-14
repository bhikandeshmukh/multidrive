# MultiDrive for Android

Flutter app with the same light + orange look as the desktop app.

**0.1:** Hugging Face buckets — browse, search, sort, open, share, rename, move
and delete (moves re-use the file's Xet hash, nothing is re-uploaded). Tokens
are kept in Android's encrypted storage.

**Next:** uploads and Telegram drives through the Rust core
(`flutter_rust_bridge`), and the drives in Android's Files app
(DocumentsProvider). See [docs/PLATFORMS.md](../../docs/PLATFORMS.md).

```bash
flutter pub get
flutter run                     # on a phone or emulator
flutter test --update-goldens   # renders the screens to test/goldens/*.png
flutter build apk --release
```

Release signing: set the `ANDROID_KEYSTORE_BASE64` and
`ANDROID_KEYSTORE_PASSWORD` repository secrets (key alias `multidrive`).
Without them CI signs with a debug key.
