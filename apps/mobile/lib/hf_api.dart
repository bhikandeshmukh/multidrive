// Hugging Face Storage Bucket API: list, download, delete and move files.
//
// Moves and renames re-use the file's Xet hash in one batch request, so
// nothing is downloaded or uploaded again. Uploading new files needs the Xet
// protocol and comes with the Rust core.

import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;

import 'models.dart';

class HfError implements Exception {
  HfError(this.message);
  final String message;
  @override
  String toString() => message;
}

class HfApi {
  HfApi(this.token, this.bucket, {this.endpoint = 'https://huggingface.co'});

  final String token;
  final String bucket;
  final String endpoint;
  final http.Client _client = http.Client();

  Map<String, String> get _auth => {'Authorization': 'Bearer $token', 'User-Agent': 'MultiDrive-Android/0.1'};

  static String encodePath(String path) => path.split('/').map(Uri.encodeComponent).join('/');

  Future<http.Response> _get(String url) async {
    try {
      final r = await _client.get(Uri.parse(url), headers: _auth).timeout(const Duration(seconds: 30));
      if (r.statusCode == 401) throw HfError('Hugging Face rejected the token.');
      if (r.statusCode == 403) throw HfError('This token cannot access $bucket.');
      if (r.statusCode == 404) throw HfError('Not found: $bucket.');
      if (r.statusCode >= 400) throw HfError('Hugging Face answered HTTP ${r.statusCode}.');
      return r;
    } on SocketException {
      throw HfError('No internet connection.');
    } on HttpException catch (e) {
      throw HfError('Network error: ${e.message}');
    }
  }

  /// Account name the token belongs to.
  Future<String> whoami() async {
    final r = await _get('$endpoint/api/whoami-v2');
    final j = jsonDecode(r.body) as Map<String, dynamic>;
    return (j['name'] as String?) ?? '';
  }

  /// Checks that the bucket exists and the token can see it.
  Future<void> checkBucket() async {
    await _get('$endpoint/api/buckets/$bucket');
  }

  /// Bytes used by the bucket and the account quota (100 GB free, 1 TB Pro).
  Future<Usage> usage() async {
    final r = await _get('$endpoint/api/buckets/$bucket');
    final j = jsonDecode(r.body) as Map<String, dynamic>;
    final used = (j['size'] as num?)?.toInt() ?? (j['usedStorage'] as num?)?.toInt() ?? 0;
    var quota = 100 * 1000 * 1000 * 1000;
    try {
      final w = jsonDecode((await _get('$endpoint/api/whoami-v2')).body) as Map<String, dynamic>;
      if (w['isPro'] == true) quota = 1000 * 1000 * 1000 * 1000;
    } catch (_) {}
    return Usage(used, quota);
  }

  /// Direct children of `prefix` ("" = root).
  Future<List<Entry>> list(String prefix, {bool recursive = false}) async {
    final params = '?recursive=$recursive&limit=5000';
    var url = prefix.isEmpty
        ? '$endpoint/api/buckets/$bucket/tree$params'
        : '$endpoint/api/buckets/$bucket/tree/${encodePath(prefix)}$params';
    final out = <Entry>[];
    while (true) {
      final r = await _get(url);
      final list = jsonDecode(r.body) as List<dynamic>;
      for (final e in list) {
        final entry = Entry.fromTree(e as Map<String, dynamic>);
        if (entry.path == prefix) continue;
        out.add(entry);
      }
      final next = _nextLink(r.headers['link']);
      if (next == null) break;
      url = next;
    }
    return out;
  }

  static String? _nextLink(String? header) {
    if (header == null) return null;
    for (final part in header.split(',')) {
      final m = RegExp(r'<([^>]+)>;\s*rel="?next"?').firstMatch(part.trim());
      if (m != null) return m.group(1);
    }
    return null;
  }

  /// Downloads a file to `dest`, reporting progress (0..1).
  Future<File> download(Entry e, File dest, {void Function(double)? onProgress}) async {
    final req = http.Request('GET', Uri.parse('$endpoint/buckets/$bucket/resolve/${encodePath(e.path)}'));
    req.headers.addAll(_auth);
    final http.StreamedResponse resp;
    try {
      resp = await _client.send(req);
    } on SocketException {
      throw HfError('No internet connection.');
    }
    if (resp.statusCode >= 400) throw HfError('Download failed (HTTP ${resp.statusCode}).');
    final total = resp.contentLength ?? e.size;
    await dest.parent.create(recursive: true);
    final tmp = File('${dest.path}.part');
    final sink = tmp.openWrite();
    var done = 0;
    await for (final chunk in resp.stream) {
      sink.add(chunk);
      done += chunk.length;
      if (total > 0) onProgress?.call(done / total);
    }
    await sink.close();
    if (await dest.exists()) await dest.delete();
    return tmp.rename(dest.path);
  }

  Future<void> _batch(List<Map<String, dynamic>> ops) async {
    if (ops.isEmpty) return;
    final body = ops.map(jsonEncode).join('\n');
    final r = await _client.post(
      Uri.parse('$endpoint/api/buckets/$bucket/batch'),
      headers: {..._auth, 'content-type': 'application/x-ndjson'},
      body: '$body\n',
    );
    if (r.statusCode >= 400) throw HfError('Hugging Face refused the change (HTTP ${r.statusCode}).');
  }

  /// All files under a path (the path itself when it is a file).
  Future<List<Entry>> _files(Entry e) async {
    if (!e.isDir) return [e];
    final all = await list(e.path, recursive: true);
    return all.where((x) => !x.isDir).toList();
  }

  Future<void> delete(List<Entry> entries) async {
    final ops = <Map<String, dynamic>>[];
    for (final e in entries) {
      for (final f in await _files(e)) {
        ops.add({'type': 'deleteFile', 'path': f.path});
      }
    }
    await _batch(ops);
  }

  /// Moves (or renames) an entry to `newPath`, files and folders alike.
  Future<void> move(Entry e, String newPath) async {
    final files = await _files(e);
    final ops = <Map<String, dynamic>>[];
    for (final f in files) {
      final hash = f.xetHash;
      if (hash == null) throw HfError('${f.name} cannot be moved (no Xet hash).');
      final dest = e.isDir ? newPath + f.path.substring(e.path.length) : newPath;
      ops.add({
        'type': 'addFile',
        'path': dest,
        'xetHash': hash,
        'mtime': (f.modified ?? DateTime.now()).millisecondsSinceEpoch,
      });
    }
    for (final f in files) {
      ops.add({'type': 'deleteFile', 'path': f.path});
    }
    await _batch(ops);
  }
}
