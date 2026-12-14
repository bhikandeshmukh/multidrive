// Settings: theme, drives (rename / read-only / remove) and about.

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../models.dart';
import '../theme.dart';
import '../widgets.dart';

const appVersion = '0.1.0';

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final c = MdColors.of(context);
    Widget group(List<Widget> rows) {
      final children = <Widget>[];
      for (var i = 0; i < rows.length; i++) {
        children.add(rows[i]);
        if (i + 1 < rows.length) children.add(Divider(height: 1, color: c.divider));
      }
      return MdCard(padding: EdgeInsets.zero, child: Column(children: children));
    }

    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: ListView(
        padding: const EdgeInsets.fromLTRB(12, 0, 12, 32),
        children: [
          const Caption('Appearance'),
          group([
            Padding(
              padding: const EdgeInsets.all(14),
              child: Row(children: [
                Icon(Icons.palette_outlined, color: c.text),
                const SizedBox(width: 14),
                Expanded(child: Text('Theme', style: TextStyle(color: c.text))),
                SegmentedButton<ThemeMode>(
                  showSelectedIcon: false,
                  style: SegmentedButton.styleFrom(
                    selectedBackgroundColor: c.accent,
                    selectedForegroundColor: c.accentText,
                    foregroundColor: c.text,
                    side: BorderSide(color: c.border),
                    visualDensity: VisualDensity.compact,
                  ),
                  segments: const [
                    ButtonSegment(value: ThemeMode.light, label: Text('Light')),
                    ButtonSegment(value: ThemeMode.dark, label: Text('Dark')),
                    ButtonSegment(value: ThemeMode.system, label: Text('System')),
                  ],
                  selected: {state.themeMode},
                  onSelectionChanged: (s) => state.setTheme(s.first),
                ),
              ]),
            ),
          ]),
          if (state.accounts.isNotEmpty) ...[
            const Caption('Drives'),
            group([
              for (final a in state.accounts)
                ListTile(
                  leading: DriveGlyph(a, size: 32),
                  title: Text(a.label, style: TextStyle(color: c.text)),
                  subtitle: Text(a.target, style: TextStyle(color: c.textTertiary, fontSize: 12)),
                  trailing: Icon(Icons.chevron_right, color: c.textTertiary),
                  onTap: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => DriveSettingsScreen(account: a))),
                ),
            ]),
          ],
          const Caption('About'),
          group([
            Padding(
              padding: const EdgeInsets.all(16),
              child: Row(children: [
                Container(
                  width: 52,
                  height: 52,
                  decoration: BoxDecoration(color: c.accent.withValues(alpha: 0.14), borderRadius: BorderRadius.circular(10)),
                  child: Center(child: DriveIcon(size: 30, color: c.accent)),
                ),
                const SizedBox(width: 14),
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text('MultiDrive', style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600, color: c.text)),
                    Text('Version $appVersion · Made by Bhikan Deshmukh', style: TextStyle(fontSize: 12, color: c.textSecondary)),
                    Text('GPL-3.0-or-later · design after rustyfiles (MIT)', style: TextStyle(fontSize: 12, color: c.textTertiary)),
                  ]),
                ),
              ]),
            ),
          ]),
        ],
      ),
    );
  }
}

class DriveSettingsScreen extends StatefulWidget {
  const DriveSettingsScreen({super.key, required this.account});
  final Account account;

  @override
  State<DriveSettingsScreen> createState() => _DriveSettingsScreenState();
}

class _DriveSettingsScreenState extends State<DriveSettingsScreen> {
  late final _label = TextEditingController(text: widget.account.label);

  @override
  void dispose() {
    _label.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final c = MdColors.of(context);
    final a = widget.account;
    return Scaffold(
      appBar: AppBar(title: Text(a.label)),
      body: ListView(padding: const EdgeInsets.all(12), children: [
        MdCard(
          padding: const EdgeInsets.all(16),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Name', style: TextStyle(color: c.text)),
            const SizedBox(height: 6),
            TextField(
              controller: _label,
              style: TextStyle(color: c.text),
              onSubmitted: (v) {
                if (v.trim().isEmpty) return;
                a.label = v.trim();
                state.update(a);
                toast(context, 'Saved.');
              },
            ),
            const SizedBox(height: 8),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              value: a.readOnly,
              onChanged: (v) {
                a.readOnly = v;
                state.update(a);
                setState(() {});
              },
              title: Text('Read-only', style: TextStyle(color: c.text, fontSize: 14)),
            ),
            Text('${a.service == Service.huggingFace ? 'Bucket' : 'Channel'}: ${a.target}', style: TextStyle(fontSize: 12, color: c.textTertiary)),
          ]),
        ),
        const SizedBox(height: 16),
        OutlinedButton.icon(
          icon: Icon(Icons.delete_outline, color: c.danger),
          label: Text('Remove drive from this phone', style: TextStyle(color: c.danger)),
          onPressed: () async {
            final ok = await showDialog<bool>(
              context: context,
              builder: (ctx) => AlertDialog(
                title: Text('Remove ${a.label}?', style: TextStyle(fontSize: 16, color: c.text)),
                content: Text('The token is deleted from this phone. Files in the bucket stay.', style: TextStyle(color: c.textSecondary)),
                actions: [
                  TextButton(onPressed: () => Navigator.of(ctx).pop(false), child: const Text('Cancel')),
                  FilledButton(onPressed: () => Navigator.of(ctx).pop(true), child: const Text('Remove')),
                ],
              ),
            );
            if (ok != true) return;
            await state.remove(a);
            if (context.mounted) Navigator.of(context).popUntil((r) => r.isFirst);
          },
        ),
      ]),
    );
  }
}
