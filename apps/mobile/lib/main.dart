// MultiDrive for Android.
//
// Copyright (C) 2026 Bhikan Deshmukh (https://github.com/bhikandeshmukh).
// GPL-3.0-or-later. Design follows rustyfiles by Ozer Guzel (MIT).

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_state.dart';
import 'screens/home.dart';
import 'theme.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final state = AppState()..load();
  runApp(AppScope(state: state, child: const MultiDriveApp()));
}

class MultiDriveApp extends StatelessWidget {
  const MultiDriveApp({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    return MaterialApp(
      title: 'MultiDrive',
      debugShowCheckedModeBanner: false,
      theme: buildTheme(MdColors.light),
      darkTheme: buildTheme(MdColors.darkTheme),
      themeMode: state.themeMode,
      builder: (context, child) {
        final c = MdColors.of(context);
        SystemChrome.setSystemUIOverlayStyle(SystemUiOverlayStyle(
          statusBarColor: Colors.transparent,
          statusBarIconBrightness: c.dark ? Brightness.light : Brightness.dark,
          systemNavigationBarColor: c.window,
          systemNavigationBarIconBrightness: c.dark ? Brightness.light : Brightness.dark,
        ));
        return child!;
      },
      home: const HomeScreen(),
    );
  }
}
