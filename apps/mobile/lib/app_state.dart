// App-wide state: accounts and theme.

import 'package:flutter/material.dart';

import 'hf_api.dart';
import 'models.dart';
import 'store.dart';

class AppState extends ChangeNotifier {
  List<Account> accounts = [];
  ThemeMode themeMode = ThemeMode.light;
  final Map<String, Usage> usage = {};
  bool loaded = false;

  Future<void> load() async {
    accounts = await Store.loadAccounts();
    themeMode = switch (await Store.themeMode()) {
      'dark' => ThemeMode.dark,
      'system' => ThemeMode.system,
      _ => ThemeMode.light,
    };
    loaded = true;
    notifyListeners();
    refreshUsage();
  }

  Future<HfApi?> api(Account a) async {
    final t = await Store.token(a.id);
    if (t == null) return null;
    return HfApi(t, a.target);
  }

  Future<void> refreshUsage() async {
    for (final a in accounts.where((a) => a.service == Service.huggingFace)) {
      try {
        final api = await this.api(a);
        if (api == null) continue;
        usage[a.id] = await api.usage();
        notifyListeners();
      } catch (_) {}
    }
  }

  String _newId(String label) {
    final base = label.toLowerCase().replaceAll(RegExp(r'[^a-z0-9]+'), '-').replaceAll(RegExp(r'^-|-$'), '');
    var id = base.isEmpty ? 'drive' : base;
    var n = 2;
    while (accounts.any((a) => a.id == id)) {
      id = '$base-$n';
      n++;
    }
    return id;
  }

  /// Checks the token and bucket, then saves the account. Returns the HF user name.
  Future<String> addHf({required String label, required String bucket, required String token, bool readOnly = false}) async {
    final b = bucket.trim().replaceAll(RegExp(r'^https?://huggingface.co/buckets/'), '').replaceAll(RegExp(r'/+$'), '');
    if (b.split('/').length < 2) throw HfError('Bucket must look like owner/bucket.');
    final t = token.trim();
    if (!t.startsWith('hf_')) throw HfError('That does not look like a Hugging Face token (hf_...).');
    final api = HfApi(t, b);
    final who = await api.whoami();
    await api.checkBucket();
    final name = label.trim().isEmpty ? b.split('/').last : label.trim();
    final acc = Account(id: _newId(name), label: name, service: Service.huggingFace, target: b, readOnly: readOnly);
    await Store.setToken(acc.id, t);
    accounts.add(acc);
    await Store.saveAccounts(accounts);
    notifyListeners();
    refreshUsage();
    return who;
  }

  Future<void> update(Account a) async {
    await Store.saveAccounts(accounts);
    notifyListeners();
  }

  Future<void> remove(Account a) async {
    accounts.removeWhere((x) => x.id == a.id);
    usage.remove(a.id);
    await Store.deleteToken(a.id);
    await Store.saveAccounts(accounts);
    notifyListeners();
  }

  Future<void> setTheme(ThemeMode m) async {
    themeMode = m;
    await Store.setThemeMode(switch (m) {
      ThemeMode.dark => 'dark',
      ThemeMode.system => 'system',
      _ => 'light',
    });
    notifyListeners();
  }
}

class AppScope extends InheritedNotifier<AppState> {
  const AppScope({super.key, required AppState state, required super.child}) : super(notifier: state);

  static AppState of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<AppScope>()!.notifier!;

  static AppState read(BuildContext context) => context.getInheritedWidgetOfExactType<AppScope>()!.notifier!;
}
