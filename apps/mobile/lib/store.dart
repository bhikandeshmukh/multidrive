// Accounts and tokens, kept in Android's encrypted storage (Keystore).

import 'dart:convert';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'models.dart';

class Store {
  static const _storage = FlutterSecureStorage(aOptions: AndroidOptions(encryptedSharedPreferences: true));
  static const _accountsKey = 'accounts';

  static Future<List<Account>> loadAccounts() async {
    final raw = await _storage.read(key: _accountsKey);
    if (raw == null || raw.isEmpty) return [];
    try {
      final list = jsonDecode(raw) as List<dynamic>;
      return list.map((e) => Account.fromJson(e as Map<String, dynamic>)).toList();
    } catch (_) {
      return [];
    }
  }

  static Future<void> saveAccounts(List<Account> accounts) async {
    await _storage.write(key: _accountsKey, value: jsonEncode(accounts.map((a) => a.toJson()).toList()));
  }

  static Future<String?> token(String accountId) => _storage.read(key: 'token:$accountId');

  static Future<void> setToken(String accountId, String token) => _storage.write(key: 'token:$accountId', value: token);

  static Future<void> deleteToken(String accountId) => _storage.delete(key: 'token:$accountId');

  static Future<String> themeMode() async => await _storage.read(key: 'theme') ?? 'light';

  static Future<void> setThemeMode(String mode) => _storage.write(key: 'theme', value: mode);
}
