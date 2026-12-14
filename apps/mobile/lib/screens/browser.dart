// File browser for one drive: address bar, search, sort, details list,
// file sheet (open, share, rename, move, delete) and a status bar.

import 'dart:io';

import 'package:flutter/material.dart';
import 'package:open_filex/open_filex.dart';
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

import '../app_state.dart';
import '../hf_api.dart';
import '../models.dart';
import '../theme.dart';
import '../widgets.dart';

enum SortBy { name, modified, type, size }

class BrowserScreen extends StatefulWidget {
  const BrowserScreen({super.key, required this.account, this.previewEntries});
  final Account account;

  /// Entries to show without network (screenshots and tests).
  final List<Entry>? previewEntries;

  @override
  State<BrowserScreen> createState() => _BrowserScreenState();
}

class _BrowserScreenState extends State<BrowserScreen> {
  HfApi? _api;
  String _path = '';
  List<Entry> _entries = [];
  bool _loading = true;
  String? _error;
  bool _searching = false;
  final _search = TextEditingController();
  SortBy _sort = SortBy.name;
  bool _desc = false;
  int _loadSeq = 0;

  Account get account => widget.account;

  @override
  void initState() {
    super.initState();
    _search.addListener(() => setState(() {}));
    _init();
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  Future<void> _init() async {
    final preview = widget.previewEntries;
    if (preview != null) {
      setState(() {
        _entries = preview;
        _loading = false;
      });
      return;
    }
    _api = await AppScope.read(context).api(account);
    if (_api == null) {
      setState(() {
        _loading = false;
        _error = 'The token for this drive is missing. Remove the drive and add it again.';
      });
      return;
    }
    await _load();
  }

  Future<void> _load() async {
    final api = _api;
    if (api == null) return;
    final seq = ++_loadSeq;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final list = await api.list(_path);
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _entries = list;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _loading = false;
        _error = e.toString();
      });
    }
  }

  void _open(String path) {
    _search.clear();
    _searching = false;
    _path = path;
    _load();
  }

  bool get _canUp => _path.isNotEmpty;

  void _up() {
    if (!_canUp) return;
    final i = _path.lastIndexOf('/');
    _open(i < 0 ? '' : _path.substring(0, i));
  }

  List<Entry> get _visible {
    final q = _search.text.trim().toLowerCase();
    final v = _entries.where((e) => q.isEmpty || e.name.toLowerCase().contains(q)).toList();
    v.sort((a, b) {
      if (a.isDir != b.isDir) return a.isDir ? -1 : 1;
      final o = switch (_sort) {
        SortBy.name => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
        SortBy.modified => (a.modified ?? DateTime(0)).compareTo(b.modified ?? DateTime(0)),
        SortBy.type => typeLabel(a).compareTo(typeLabel(b)),
        SortBy.size => a.size.compareTo(b.size),
      };
      return _desc ? -o : o;
    });
    return v;
  }

  // ---------------------------------------------------------------- actions

  Future<File?> _fetch(Entry e) async {
    final api = _api!;
    final dir = await getTemporaryDirectory();
    final dest = File('${dir.path}/${account.id}/${e.path}');
    if (await dest.exists() && await dest.length() == e.size) return dest;
    if (!mounted) return null;
    final progress = ValueNotifier<double>(0);
    var cancelled = false;
    showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) {
        final c = MdColors.of(ctx);
        return AlertDialog(
          title: Text('Downloading', style: TextStyle(fontSize: 16, color: c.text)),
          content: ValueListenableBuilder<double>(
            valueListenable: progress,
            builder: (_, v, __) => Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(e.name, style: TextStyle(color: c.textSecondary), overflow: TextOverflow.ellipsis),
              const SizedBox(height: 12),
              LinearProgressIndicator(value: v > 0 ? v : null, minHeight: 4, borderRadius: BorderRadius.circular(4)),
              const SizedBox(height: 8),
              Text('${(v * 100).toStringAsFixed(0)}% of ${humanSize(e.size)}', style: TextStyle(fontSize: 12, color: c.textTertiary)),
            ]),
          ),
          actions: [
            TextButton(
              onPressed: () {
                cancelled = true;
                Navigator.of(ctx).pop();
              },
              child: const Text('Hide'),
            ),
          ],
        );
      },
    );
    try {
      final f = await api.download(e, dest, onProgress: (v) => progress.value = v);
      if (mounted && !cancelled) Navigator.of(context).pop();
      return cancelled ? null : f;
    } catch (err) {
      if (mounted && !cancelled) Navigator.of(context).pop();
      if (mounted) toast(context, err.toString(), error: true);
      return null;
    }
  }

  Future<void> _openFile(Entry e) async {
    final f = await _fetch(e);
    if (f == null) return;
    final r = await OpenFilex.open(f.path);
    if (r.type != ResultType.done && mounted) toast(context, 'No app can open ${e.name}.', error: true);
  }

  Future<void> _share(Entry e) async {
    final f = await _fetch(e);
    if (f == null) return;
    await Share.shareXFiles([XFile(f.path)], text: e.name);
  }

  Future<void> _run(String done, Future<void> Function() op) async {
    try {
      await op();
      if (mounted) toast(context, done);
    } catch (e) {
      if (mounted) toast(context, e.toString(), error: true);
    }
    await _load();
  }

  Future<String?> _ask(String title, String initial, String action) {
    final ctl = TextEditingController(text: initial);
    return showDialog<String>(
      context: context,
      builder: (ctx) {
        final c = MdColors.of(ctx);
        return AlertDialog(
          title: Text(title, style: TextStyle(fontSize: 16, color: c.text)),
          content: TextField(controller: ctl, autofocus: true, style: TextStyle(color: c.text)),
          actions: [
            TextButton(onPressed: () => Navigator.of(ctx).pop(), child: const Text('Cancel')),
            FilledButton(onPressed: () => Navigator.of(ctx).pop(ctl.text.trim()), child: Text(action)),
          ],
        );
      },
    );
  }

  Future<void> _rename(Entry e) async {
    final name = await _ask('Rename', e.name, 'Rename');
    if (name == null || name.isEmpty || name == e.name) return;
    if (name.contains('/')) {
      if (mounted) toast(context, 'Names cannot contain /', error: true);
      return;
    }
    final parent = e.path.contains('/') ? e.path.substring(0, e.path.lastIndexOf('/') + 1) : '';
    await _run('Renamed.', () => _api!.move(e, '$parent$name'));
  }

  Future<void> _move(Entry e) async {
    final folder = await _ask('Move to folder', _path, 'Move');
    if (folder == null) return;
    final clean = folder.replaceAll(RegExp(r'^/+|/+$'), '');
    final dest = clean.isEmpty ? e.name : '$clean/${e.name}';
    if (dest == e.path) return;
    await _run('Moved to /${clean.isEmpty ? '' : clean}', () => _api!.move(e, dest));
  }

  Future<void> _delete(Entry e) async {
    final c = MdColors.of(context);
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text('Delete ${e.name}?', style: TextStyle(fontSize: 16, color: c.text)),
        content: Text(
          e.isDir ? 'The folder and everything in it is deleted from the bucket.' : 'The file is deleted from the bucket.',
          style: TextStyle(color: c.textSecondary),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.of(ctx).pop(false), child: const Text('Cancel')),
          FilledButton(
            style: FilledButton.styleFrom(backgroundColor: c.danger, foregroundColor: Colors.white),
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (ok == true) await _run('Deleted.', () => _api!.delete([e]));
  }

  void _sheet(Entry e) {
    final c = MdColors.of(context);
    final ro = account.readOnly;
    Widget action(IconData icon, String label, VoidCallback onTap, {Color? color}) => ListTile(
          leading: Icon(icon, color: color ?? c.text),
          title: Text(label, style: TextStyle(color: color ?? c.text)),
          dense: true,
          onTap: () {
            Navigator.of(context).pop();
            onTap();
          },
        );
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 0, 20, 12),
            child: Row(children: [
              FileGlyph(e, size: 40),
              const SizedBox(width: 14),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(e.name, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600, color: c.text), maxLines: 2, overflow: TextOverflow.ellipsis),
                  const SizedBox(height: 2),
                  Text(
                    [typeLabel(e), if (!e.isDir) humanSize(e.size), whenText(e.modified)].where((s) => s.isNotEmpty).join(' · '),
                    style: TextStyle(fontSize: 12, color: c.textSecondary),
                  ),
                ]),
              ),
            ]),
          ),
          Divider(height: 1, color: c.divider),
          if (e.isDir) action(Icons.folder_open_outlined, 'Open', () => _open(e.path)),
          if (!e.isDir) action(Icons.open_in_new, 'Open', () => _openFile(e)),
          if (!e.isDir) action(Icons.share_outlined, 'Share / save', () => _share(e)),
          if (!ro) action(Icons.drive_file_rename_outline, 'Rename', () => _rename(e)),
          if (!ro) action(Icons.drive_file_move_outline, 'Move', () => _move(e)),
          if (!ro) action(Icons.delete_outline, 'Delete', () => _delete(e), color: c.danger),
          const SizedBox(height: 8),
        ]),
      ),
    );
  }

  void _sortMenu() {
    final c = MdColors.of(context);
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          for (final (s, label) in [
            (SortBy.name, 'Name'),
            (SortBy.modified, 'Date modified'),
            (SortBy.type, 'Type'),
            (SortBy.size, 'Size'),
          ])
            ListTile(
              dense: true,
              title: Text(label, style: TextStyle(color: c.text)),
              trailing: _sort == s ? Icon(_desc ? Icons.arrow_downward : Icons.arrow_upward, size: 18, color: c.accent) : null,
              onTap: () {
                setState(() {
                  if (_sort == s) {
                    _desc = !_desc;
                  } else {
                    _sort = s;
                    _desc = s == SortBy.modified || s == SortBy.size;
                  }
                });
                Navigator.of(ctx).pop();
              },
            ),
          const SizedBox(height: 8),
        ]),
      ),
    );
  }

  // ----------------------------------------------------------------- build

  Widget _addressBar(MdColors c) {
    final parts = _path.isEmpty ? <String>[] : _path.split('/');
    final crumbs = <Widget>[
      InkWell(
        borderRadius: BorderRadius.circular(4),
        onTap: () => _open(''),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
          child: Text(account.label,
              style: TextStyle(fontSize: 14, color: parts.isEmpty ? c.text : c.textSecondary, fontWeight: parts.isEmpty ? FontWeight.w600 : FontWeight.w400)),
        ),
      ),
    ];
    for (var i = 0; i < parts.length; i++) {
      final target = parts.sublist(0, i + 1).join('/');
      final last = i == parts.length - 1;
      crumbs.add(Icon(Icons.chevron_right, size: 14, color: c.textTertiary));
      crumbs.add(InkWell(
        borderRadius: BorderRadius.circular(4),
        onTap: () => _open(target),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
          child: Text(parts[i], style: TextStyle(fontSize: 14, color: last ? c.text : c.textSecondary, fontWeight: last ? FontWeight.w600 : FontWeight.w400)),
        ),
      ));
    }
    return Container(
      height: 40,
      margin: const EdgeInsets.fromLTRB(12, 0, 12, 8),
      padding: const EdgeInsets.symmetric(horizontal: 4),
      decoration: BoxDecoration(color: c.hover, borderRadius: BorderRadius.circular(8), border: Border.all(color: c.border)),
      child: Row(children: [
        IconButton(
          visualDensity: VisualDensity.compact,
          icon: Icon(Icons.arrow_upward, size: 18, color: _canUp ? c.text : c.textTertiary),
          onPressed: _canUp ? _up : null,
        ),
        Expanded(
          child: LayoutBuilder(
            builder: (_, box) => SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              reverse: true,
              child: ConstrainedBox(constraints: BoxConstraints(minWidth: box.maxWidth), child: Row(children: crumbs)),
            ),
          ),
        ),
      ]),
    );
  }

  Widget _row(Entry e, MdColors c) {
    return InkWell(
      onTap: () => e.isDir ? _open(e.path) : _openFile(e),
      onLongPress: () => _sheet(e),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        child: Row(children: [
          FileGlyph(e, size: 28),
          const SizedBox(width: 14),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(e.name, style: TextStyle(fontSize: 15, color: c.text), maxLines: 1, overflow: TextOverflow.ellipsis),
              const SizedBox(height: 2),
              Text(
                [whenText(e.modified), e.isDir ? 'File folder' : humanSize(e.size)].where((s) => s.isNotEmpty).join(' · '),
                style: TextStyle(fontSize: 12, color: c.textSecondary),
              ),
            ]),
          ),
          IconButton(
            visualDensity: VisualDensity.compact,
            icon: Icon(Icons.more_vert, size: 20, color: c.textTertiary),
            onPressed: () => _sheet(e),
          ),
        ]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    final items = _visible;
    return PopScope(
      canPop: !_canUp,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _up();
      },
      child: Scaffold(
        appBar: AppBar(
          title: _searching
              ? TextField(
                  controller: _search,
                  autofocus: true,
                  style: TextStyle(color: c.text, fontSize: 16),
                  decoration: InputDecoration(
                    hintText: 'Search ${_path.isEmpty ? account.label : _path.split('/').last}',
                    filled: false,
                    border: InputBorder.none,
                    enabledBorder: InputBorder.none,
                    focusedBorder: InputBorder.none,
                  ),
                )
              : Row(children: [
                  DriveGlyph(account, size: 26),
                  const SizedBox(width: 10),
                  Expanded(child: Text(account.label, overflow: TextOverflow.ellipsis)),
                ]),
          actions: [
            IconButton(
              tooltip: 'Search',
              icon: Icon(_searching ? Icons.close : Icons.search, color: c.textSecondary),
              onPressed: () => setState(() {
                _searching = !_searching;
                if (!_searching) _search.clear();
              }),
            ),
            IconButton(tooltip: 'Sort', icon: Icon(Icons.swap_vert, color: c.textSecondary), onPressed: _sortMenu),
            IconButton(tooltip: 'Refresh', icon: Icon(Icons.refresh, color: c.textSecondary), onPressed: _load),
          ],
        ),
        body: Column(children: [
          _addressBar(c),
          Expanded(
            child: Container(
              margin: const EdgeInsets.fromLTRB(8, 0, 8, 0),
              decoration: BoxDecoration(
                color: c.content,
                borderRadius: const BorderRadius.vertical(top: Radius.circular(8)),
                border: Border.all(color: c.border),
              ),
              clipBehavior: Clip.antiAlias,
              child: Column(children: [
                if (_loading) LinearProgressIndicator(minHeight: 2, color: c.accent, backgroundColor: Colors.transparent),
                Expanded(
                  child: _error != null
                      ? _message(c, Icons.cloud_off_outlined, _error!, retry: true)
                      : (!_loading && items.isEmpty)
                          ? _message(c, Icons.folder_open_outlined, _search.text.isEmpty ? 'This folder is empty.' : 'Nothing matches.')
                          : RefreshIndicator(
                              color: c.accent,
                              onRefresh: _load,
                              child: ListView.separated(
                                physics: const AlwaysScrollableScrollPhysics(),
                                itemCount: items.length,
                                separatorBuilder: (_, __) => Divider(height: 1, indent: 58, color: c.divider),
                                itemBuilder: (_, i) => _row(items[i], c),
                              ),
                            ),
                ),
                Container(
                  height: 34,
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  decoration: BoxDecoration(border: Border(top: BorderSide(color: c.divider))),
                  child: Row(children: [
                    Text('${items.length} item${items.length == 1 ? '' : 's'}', style: TextStyle(fontSize: 12, color: c.textSecondary)),
                    const Spacer(),
                    if (account.readOnly) Text('Read-only', style: TextStyle(fontSize: 12, color: c.textTertiary)),
                  ]),
                ),
              ]),
            ),
          ),
        ]),
      ),
    );
  }

  Widget _message(MdColors c, IconData icon, String text, {bool retry = false}) {
    return ListView(physics: const AlwaysScrollableScrollPhysics(), children: [
      const SizedBox(height: 120),
      Icon(icon, size: 44, color: c.textTertiary),
      const SizedBox(height: 12),
      Padding(
        padding: const EdgeInsets.symmetric(horizontal: 32),
        child: Text(text, textAlign: TextAlign.center, style: TextStyle(color: c.textSecondary)),
      ),
      if (retry) ...[
        const SizedBox(height: 16),
        Center(child: OutlinedButton(onPressed: _load, child: const Text('Try again'))),
      ],
    ]);
  }
}
