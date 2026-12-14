// Home: every drive as a "This PC" tile, plus add / settings.

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../models.dart';
import '../theme.dart';
import '../widgets.dart';
import 'add_account.dart';
import 'browser.dart';
import 'settings.dart';

class HomeScreen extends StatelessWidget {
  const HomeScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final c = MdColors.of(context);
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 16,
        title: Row(children: [
          Container(
            width: 32,
            height: 32,
            decoration: BoxDecoration(color: c.accent.withValues(alpha: 0.14), borderRadius: BorderRadius.circular(8)),
            child: Center(child: DriveIcon(size: 20, color: c.accent)),
          ),
          const SizedBox(width: 10),
          const Text('MultiDrive'),
        ]),
        actions: [
          IconButton(
            tooltip: 'Settings',
            icon: Icon(Icons.settings_outlined, color: c.textSecondary),
            onPressed: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => const SettingsScreen())),
          ),
          const SizedBox(width: 4),
        ],
      ),
      floatingActionButton: state.accounts.isEmpty
          ? null
          : FloatingActionButton.extended(
              backgroundColor: c.accent,
              foregroundColor: c.accentText,
              elevation: 2,
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
              onPressed: () => _add(context),
              icon: const Icon(Icons.add),
              label: const Text('Add drive', style: TextStyle(fontWeight: FontWeight.w600)),
            ),
      body: !state.loaded
          ? const Center(child: CircularProgressIndicator())
          : state.accounts.isEmpty
              ? _Empty(onAdd: () => _add(context))
              : RefreshIndicator(
                  color: c.accent,
                  onRefresh: state.refreshUsage,
                  child: ListView(
                    padding: const EdgeInsets.fromLTRB(12, 0, 12, 96),
                    children: [
                      Caption('Devices and drives (${state.accounts.length})'),
                      for (final a in state.accounts) ...[
                        _DriveTile(account: a, usage: state.usage[a.id]),
                        const SizedBox(height: 8),
                      ],
                    ],
                  ),
                ),
    );
  }

  void _add(BuildContext context) {
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => const AddAccountScreen()));
  }
}

class _DriveTile extends StatelessWidget {
  const _DriveTile({required this.account, required this.usage});
  final Account account;
  final Usage? usage;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    final u = usage;
    final free = u == null ? 'Checking storage…' : '${humanSize(u.quota - u.used)} free of ${humanSize(u.quota)}';
    return MdCard(
      padding: const EdgeInsets.all(14),
      onTap: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => BrowserScreen(account: account))),
      child: Row(children: [
        DriveGlyph(account, size: 44),
        const SizedBox(width: 14),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(account.label, style: TextStyle(fontSize: 15, color: c.text, fontWeight: FontWeight.w500)),
            const SizedBox(height: 2),
            Text(account.target, style: TextStyle(fontSize: 12, color: c.textTertiary), overflow: TextOverflow.ellipsis),
            const SizedBox(height: 8),
            UsageBar(u?.fraction ?? 0),
            const SizedBox(height: 6),
            Row(children: [
              Expanded(child: Text(free, style: TextStyle(fontSize: 12, color: c.textSecondary))),
              if (account.readOnly) Text('Read-only', style: TextStyle(fontSize: 12, color: c.textTertiary)),
            ]),
          ]),
        ),
        const SizedBox(width: 6),
        Icon(Icons.chevron_right, color: c.textTertiary),
      ]),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.onAdd});
  final VoidCallback onAdd;

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Container(
            width: 72,
            height: 72,
            decoration: BoxDecoration(color: c.accent.withValues(alpha: 0.12), borderRadius: BorderRadius.circular(16)),
            child: Center(child: DriveIcon(size: 40, color: c.accent)),
          ),
          const SizedBox(height: 20),
          Text('No drives yet', style: TextStyle(fontSize: 20, fontWeight: FontWeight.w600, color: c.text)),
          const SizedBox(height: 8),
          Text(
            'Open your Hugging Face bucket on this phone: browse, open, share, rename and delete files.',
            textAlign: TextAlign.center,
            style: TextStyle(color: c.textSecondary, height: 1.4),
          ),
          const SizedBox(height: 24),
          FilledButton.icon(onPressed: onAdd, icon: const Icon(Icons.add), label: const Text('Add Hugging Face bucket')),
        ]),
      ),
    );
  }
}
