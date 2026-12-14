// Renders the main screens to PNG files (golden images) so the look can be
// checked without a phone: flutter test --update-goldens

import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:multidrive/app_state.dart';
import 'package:multidrive/models.dart';
import 'package:multidrive/screens/add_account.dart';
import 'package:multidrive/screens/browser.dart';
import 'package:multidrive/screens/home.dart';
import 'package:multidrive/screens/settings.dart';
import 'package:multidrive/theme.dart';

Future<void> _loadFont(String family, List<String> files) async {
  final loader = FontLoader(family);
  for (final f in files) {
    if (File(f).existsSync()) {
      loader.addFont(Future.value(ByteData.sublistView(File(f).readAsBytesSync())));
    }
  }
  await loader.load();
}

AppState _state() {
  final s = AppState()
    ..loaded = true
    ..accounts = [
      Account(id: 'udrive', label: 'UDrive', service: Service.huggingFace, target: 'bhikandeshmukh/ultron'),
      Account(id: 'backup', label: 'HF Backup', service: Service.huggingFace, target: 'bhikandeshmukh/backup', readOnly: true),
    ];
  s.usage['udrive'] = const Usage(687300000, 100000000000);
  s.usage['backup'] = const Usage(41000000000, 100000000000);
  return s;
}

Widget _app(AppState s, Widget home, ThemeMode mode) => AppScope(
      state: s,
      child: MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: buildTheme(MdColors.light),
        darkTheme: buildTheme(MdColors.darkTheme),
        themeMode: mode,
        home: home,
      ),
    );

void main() {
  setUpAll(() async {
    final sdk = Platform.environment['FLUTTER_ROOT'] ?? '/opt/flutter';
    final fonts = '$sdk/bin/cache/artifacts/material_fonts';
    await _loadFont('Roboto', ['$fonts/Roboto-Regular.ttf', '$fonts/Roboto-Medium.ttf', '$fonts/Roboto-Bold.ttf']);
    await _loadFont('MaterialIcons', ['$fonts/MaterialIcons-Regular.otf']);
  });

  final now = DateTime.now();
  final entries = [
    Entry(path: 'Photos', isDir: true, modified: now.subtract(const Duration(hours: 2))),
    Entry(path: 'Projects', isDir: true, modified: now.subtract(const Duration(days: 5))),
    Entry(path: 'ZERODHA ALGO', isDir: true, modified: now.subtract(const Duration(hours: 7))),
    Entry(path: 'budget-q4.xlsx', isDir: false, size: 80100, modified: now.subtract(const Duration(days: 3))),
    Entry(path: 'cover-art.psd', isDir: false, size: 20600000, modified: now.subtract(const Duration(days: 4))),
    Entry(path: 'launch-trailer.mp4', isDir: false, size: 44000000, modified: now.subtract(const Duration(hours: 7))),
    Entry(path: 'pitch-deck.pdf', isDir: false, size: 2860000, modified: now.subtract(const Duration(days: 1))),
    Entry(path: 'roadmap.md', isDir: false, size: 6100, modified: now.subtract(const Duration(hours: 14))),
  ];

  for (final mode in [ThemeMode.light, ThemeMode.dark]) {
    final tag = mode == ThemeMode.light ? 'light' : 'dark';
    final screens = <String, Widget Function(AppState)>{
      'home': (_) => const HomeScreen(),
      'browser': (s) => BrowserScreen(account: s.accounts.first, previewEntries: entries),
      'add': (_) => const AddAccountScreen(),
      'settings': (_) => const SettingsScreen(),
    };
    for (final MapEntry(key: name, value: build) in screens.entries) {
      testWidgets('$name $tag', (tester) async {
        tester.view.physicalSize = const Size(1080, 2280);
        tester.view.devicePixelRatio = 2.75;
        addTearDown(tester.view.reset);
        final s = _state();
        await tester.pumpWidget(_app(s, build(s), mode));
        await tester.pump(const Duration(milliseconds: 300));
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/${name}_$tag.png'));
      });
    }
  }
}
