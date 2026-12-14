// MultiDrive look on Android: the same light surfaces, quiet strokes and
// orange accent as the desktop app (which follows the rustyfiles design by
// Ozer Guzel, MIT License).

import 'package:flutter/material.dart';

class MdColors {
  const MdColors({
    required this.dark,
    required this.window,
    required this.content,
    required this.card,
    required this.raised,
    required this.border,
    required this.divider,
    required this.text,
    required this.textSecondary,
    required this.textTertiary,
    required this.hover,
    required this.selection,
    required this.accent,
    required this.accentText,
    required this.danger,
    required this.success,
    required this.warning,
  });

  final bool dark;
  final Color window;
  final Color content;
  final Color card;
  final Color raised;
  final Color border;
  final Color divider;
  final Color text;
  final Color textSecondary;
  final Color textTertiary;
  final Color hover;
  final Color selection;
  final Color accent;
  final Color accentText;
  final Color danger;
  final Color success;
  final Color warning;

  static const orange = Color(0xFFFF6A1A);
  static const orangeLight = Color(0xFFFF8A47);
  static const hf = Color(0xFFFFD21E);
  static const tg = Color(0xFF2AABEE);
  static const folderBack = Color(0xFFE8A93A);
  static const folderFront = Color(0xFFF8C850);

  static const light = MdColors(
    dark: false,
    window: Color(0xFFE9E9E9),
    content: Color(0xFFF5F5F5),
    card: Color(0xFFFFFFFF),
    raised: Color(0xFFFFFFFF),
    border: Color(0x12000000),
    divider: Color(0x12000000),
    text: Color(0xE6000000),
    textSecondary: Color(0x9E000000),
    textTertiary: Color(0x73000000),
    hover: Color(0x0A000000),
    selection: Color(0x0F000000),
    accent: orange,
    accentText: Color(0xFFFFFFFF),
    danger: Color(0xFFC42B1C),
    success: Color(0xFF0F7B0F),
    warning: Color(0xFF9D5D00),
  );

  static const darkTheme = MdColors(
    dark: true,
    window: Color(0xFF202020),
    content: Color(0xFF1A1A1A),
    card: Color(0xFF2C2C2C),
    raised: Color(0x17FFFFFF),
    border: Color(0x14FFFFFF),
    divider: Color(0x12FFFFFF),
    text: Color(0xF0FFFFFF),
    textSecondary: Color(0xB3FFFFFF),
    textTertiary: Color(0x75FFFFFF),
    hover: Color(0x0FFFFFFF),
    selection: Color(0x16FFFFFF),
    accent: orangeLight,
    accentText: Color(0xE6000000),
    danger: Color(0xFFFF99A4),
    success: Color(0xFF6CCB5F),
    warning: Color(0xFFFCE100),
  );

  static MdColors of(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark ? darkTheme : light;
}

ThemeData buildTheme(MdColors c) {
  final scheme = ColorScheme.fromSeed(
    seedColor: MdColors.orange,
    brightness: c.dark ? Brightness.dark : Brightness.light,
  ).copyWith(
    primary: c.accent,
    onPrimary: c.accentText,
    surface: c.content,
    onSurface: c.text,
    error: c.danger,
  );
  final radius = BorderRadius.circular(6);
  return ThemeData(
    useMaterial3: true,
    fontFamily: 'Roboto',
    colorScheme: scheme,
    scaffoldBackgroundColor: c.window,
    dividerColor: c.divider,
    splashFactory: InkSparkle.splashFactory,
    appBarTheme: AppBarTheme(
      backgroundColor: c.window,
      foregroundColor: c.text,
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: false,
      titleTextStyle: TextStyle(color: c.text, fontSize: 18, fontWeight: FontWeight.w600),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: c.card,
      isDense: true,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      border: OutlineInputBorder(borderRadius: radius, borderSide: BorderSide(color: c.border)),
      enabledBorder: OutlineInputBorder(borderRadius: radius, borderSide: BorderSide(color: c.border)),
      focusedBorder: OutlineInputBorder(borderRadius: radius, borderSide: BorderSide(color: c.accent, width: 1.5)),
      hintStyle: TextStyle(color: c.textTertiary),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: c.accent,
        foregroundColor: c.accentText,
        minimumSize: const Size(64, 44),
        shape: RoundedRectangleBorder(borderRadius: radius),
        textStyle: const TextStyle(fontWeight: FontWeight.w600),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        foregroundColor: c.text,
        backgroundColor: c.card,
        minimumSize: const Size(64, 44),
        side: BorderSide(color: c.border),
        shape: RoundedRectangleBorder(borderRadius: radius),
      ),
    ),
    textButtonTheme: TextButtonThemeData(style: TextButton.styleFrom(foregroundColor: c.accent)),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: c.card,
      shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(12))),
      showDragHandle: true,
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: c.card,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: c.dark ? const Color(0xFF2C2C2C) : const Color(0xFF1F1F1F),
      contentTextStyle: const TextStyle(color: Colors.white),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(color: c.accent),
    switchTheme: SwitchThemeData(
      thumbColor: WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.selected) ? Colors.white : c.textSecondary),
      trackColor: WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.selected) ? c.accent : c.hover),
    ),
  );
}
