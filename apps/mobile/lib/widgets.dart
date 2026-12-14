// Shared widgets in the MultiDrive / rustyfiles style.

import 'package:flutter/material.dart';

import 'models.dart';
import 'theme.dart';

String humanSize(int bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  var v = bytes.toDouble();
  var i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return i == 0 ? '$bytes B' : '${v.toStringAsFixed(v >= 100 ? 0 : (v >= 10 ? 1 : 2))} ${units[i]}';
}

/// "2 h ago", "5 d ago", then dd.mm.yyyy, as rustyfiles shows dates.
String whenText(DateTime? t) {
  if (t == null) return '';
  final age = DateTime.now().difference(t);
  if (age.inSeconds < 60) return 'just now';
  if (age.inMinutes < 60) return '${age.inMinutes} min ago';
  if (age.inHours < 24) return '${age.inHours} h ago';
  if (age.inDays < 7) return '${age.inDays} d ago';
  final l = t.toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  return '${two(l.day)}.${two(l.month)}.${l.year}';
}

String typeLabel(Entry e) {
  if (e.isDir) return 'File folder';
  return switch (e.ext) {
    '' => 'File',
    'pdf' => 'PDF Document',
    'txt' => 'Text Document',
    _ => '${e.ext.toUpperCase()} File',
  };
}

/// Explorer's filled yellow folder, or a coloured symbol per file kind.
class FileGlyph extends StatelessWidget {
  const FileGlyph(this.entry, {super.key, this.size = 24});
  final Entry entry;
  final double size;

  @override
  Widget build(BuildContext context) {
    if (entry.isDir) return FolderGlyph(size: size);
    final (icon, color) = kindIcon(entry.ext);
    return Icon(icon, size: size, color: color);
  }
}

(IconData, Color) kindIcon(String ext) {
  switch (ext) {
    case 'png' || 'jpg' || 'jpeg' || 'gif' || 'webp' || 'bmp' || 'svg' || 'heic' || 'psd':
      return (Icons.image_outlined, const Color(0xFFAF52DE));
    case 'mp4' || 'mkv' || 'mov' || 'avi' || 'webm':
      return (Icons.movie_outlined, const Color(0xFFFF375F));
    case 'mp3' || 'wav' || 'flac' || 'm4a' || 'ogg':
      return (Icons.music_note_outlined, const Color(0xFFFF9F0A));
    case 'zip' || 'rar' || '7z' || 'tar' || 'gz':
      return (Icons.folder_zip_outlined, const Color(0xFFA2845E));
    case 'xls' || 'xlsx' || 'xlsm' || 'csv':
      return (Icons.table_chart_outlined, const Color(0xFF30D158));
    case 'pdf':
      return (Icons.picture_as_pdf_outlined, const Color(0xFFFF453A));
    case 'doc' || 'docx' || 'ppt' || 'pptx':
      return (Icons.description_outlined, const Color(0xFF0A84FF));
    case 'exe' || 'msi' || 'apk':
      return (Icons.apps_outlined, const Color(0xFF5E5CE6));
    case 'py' || 'rs' || 'js' || 'ts' || 'json' || 'html' || 'css' || 'dart' || 'sh' || 'bat':
      return (Icons.code, const Color(0xFF30B0C7));
    case 'txt' || 'md' || 'log':
      return (Icons.article_outlined, const Color(0xFF7D8FB3));
    default:
      return (Icons.insert_drive_file_outlined, const Color(0xFF8E8E93));
  }
}

class FolderGlyph extends StatelessWidget {
  const FolderGlyph({super.key, this.size = 24});
  final double size;

  @override
  Widget build(BuildContext context) {
    final r = Radius.circular(size * 0.1);
    return SizedBox(
      width: size,
      height: size,
      child: Stack(children: [
        Positioned(
          left: 0,
          top: size * 0.14,
          child: Container(
            width: size * 0.45,
            height: size * 0.25,
            decoration: BoxDecoration(color: MdColors.folderBack, borderRadius: BorderRadius.only(topLeft: r, topRight: r)),
          ),
        ),
        Positioned(
          left: 0,
          top: size * 0.22,
          child: Container(width: size, height: size * 0.66, decoration: BoxDecoration(color: MdColors.folderBack, borderRadius: BorderRadius.all(r))),
        ),
        Positioned(
          left: 0,
          top: size * 0.33,
          child: Container(width: size, height: size * 0.55, decoration: BoxDecoration(color: MdColors.folderFront, borderRadius: BorderRadius.all(r))),
        ),
      ]),
    );
  }
}

/// Drive icon with a service dot (yellow Hugging Face, blue Telegram).
class DriveGlyph extends StatelessWidget {
  const DriveGlyph(this.account, {super.key, this.size = 40});
  final Account account;
  final double size;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    final dot = account.service == Service.huggingFace ? MdColors.hf : MdColors.tg;
    return SizedBox(
      width: size,
      height: size,
      child: Stack(children: [
        Center(child: DriveIcon(size: size * 0.86, color: c.textSecondary)),
        Positioned(
          right: 0,
          bottom: size * 0.04,
          child: Container(
            width: size * 0.34,
            height: size * 0.34,
            decoration: BoxDecoration(color: dot, shape: BoxShape.circle, border: Border.all(color: c.card, width: 2)),
          ),
        ),
      ]),
    );
  }
}

class UsageBar extends StatelessWidget {
  const UsageBar(this.fraction, {super.key, this.height = 6});
  final double fraction;
  final double height;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    final f = fraction.clamp(0.0, 1.0);
    return ClipRRect(
      borderRadius: BorderRadius.circular(height),
      child: SizedBox(
        height: height,
        child: Stack(children: [
          Container(color: c.hover),
          FractionallySizedBox(
            widthFactor: f == 0 ? 0 : (f < 0.015 ? 0.015 : f),
            child: Container(color: f > 0.9 ? c.danger : c.accent),
          ),
        ]),
      ),
    );
  }
}

/// White card with a hairline border (Fluent card).
class MdCard extends StatelessWidget {
  const MdCard({super.key, required this.child, this.padding = const EdgeInsets.all(12), this.onTap, this.selected = false});
  final Widget child;
  final EdgeInsets padding;
  final VoidCallback? onTap;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    return Material(
      color: selected ? c.selection : c.card,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(8),
        side: BorderSide(color: selected ? c.accent.withValues(alpha: 0.55) : c.border),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(onTap: onTap, child: Padding(padding: padding, child: child)),
    );
  }
}

/// Small grey section caption.
class Caption extends StatelessWidget {
  const Caption(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(4, 16, 4, 8),
      child: Text(text, style: TextStyle(fontSize: 13, color: c.textSecondary)),
    );
  }
}

void toast(BuildContext context, String text, {bool error = false}) {
  ScaffoldMessenger.of(context)
    ..hideCurrentSnackBar()
    ..showSnackBar(SnackBar(
      content: Row(children: [
        Icon(error ? Icons.error_outline : Icons.check_circle_outline, color: error ? const Color(0xFFFF99A4) : const Color(0xFF6CCB5F), size: 18),
        const SizedBox(width: 10),
        Expanded(child: Text(text)),
      ]),
    ));
}

/// Windows-style hard drive glyph (as on the desktop app).
class DriveIcon extends StatelessWidget {
  const DriveIcon({super.key, this.size = 24, required this.color});
  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size(size, size), painter: _DrivePainter(color));
}

class _DrivePainter extends CustomPainter {
  _DrivePainter(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size s) {
    final w = s.width;
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = w * 0.07;
    final body = RRect.fromRectAndRadius(Rect.fromLTWH(w * 0.08, w * 0.25, w * 0.84, w * 0.5), Radius.circular(w * 0.11));
    canvas.drawRRect(body, stroke);
    canvas.drawLine(Offset(w * 0.08, w * 0.52), Offset(w * 0.92, w * 0.52), stroke);
    final dot = Paint()..color = color;
    canvas.drawCircle(Offset(w * 0.72, w * 0.635), w * 0.045, dot);
    canvas.drawCircle(Offset(w * 0.58, w * 0.635), w * 0.045, dot);
  }

  @override
  bool shouldRepaint(_DrivePainter old) => old.color != color;
}
