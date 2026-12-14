// Accounts and file entries.

enum Service { huggingFace, telegram }

class Account {
  Account({required this.id, required this.label, required this.service, required this.target, this.readOnly = false});

  final String id;
  String label;
  final Service service;

  /// Hugging Face: "owner/bucket". Telegram: channel name.
  final String target;
  bool readOnly;

  Map<String, dynamic> toJson() => {
        'id': id,
        'label': label,
        'service': service.name,
        'target': target,
        'readOnly': readOnly,
      };

  static Account fromJson(Map<String, dynamic> j) => Account(
        id: j['id'] as String,
        label: j['label'] as String,
        service: Service.values.firstWhere((s) => s.name == j['service'], orElse: () => Service.huggingFace),
        target: j['target'] as String,
        readOnly: j['readOnly'] as bool? ?? false,
      );
}

class Entry {
  Entry({required this.path, required this.isDir, this.size = 0, this.modified, this.xetHash});

  /// Full path inside the bucket, without a leading slash.
  final String path;
  final bool isDir;
  final int size;
  final DateTime? modified;
  final String? xetHash;

  String get name => path.contains('/') ? path.substring(path.lastIndexOf('/') + 1) : path;

  String get ext => name.contains('.') ? name.substring(name.lastIndexOf('.') + 1).toLowerCase() : '';

  static Entry fromTree(Map<String, dynamic> j) {
    final mtime = j['mtime'] ?? j['lastModified'];
    return Entry(
      path: (j['path'] as String).replaceAll(RegExp(r'^/+'), ''),
      isDir: j['type'] == 'directory',
      size: (j['size'] as num?)?.toInt() ?? 0,
      modified: mtime is String ? DateTime.tryParse(mtime) : null,
      xetHash: j['xetHash'] as String?,
    );
  }
}

/// Storage of one bucket.
class Usage {
  const Usage(this.used, this.quota);
  final int used;
  final int quota;
  double get fraction => quota <= 0 ? 0 : (used / quota).clamp(0, 1).toDouble();
}
