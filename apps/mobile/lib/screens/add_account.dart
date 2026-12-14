// Add a drive: Hugging Face now, Telegram with the Rust core.

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../theme.dart';
import '../widgets.dart';

class AddAccountScreen extends StatefulWidget {
  const AddAccountScreen({super.key});

  @override
  State<AddAccountScreen> createState() => _AddAccountScreenState();
}

class _AddAccountScreenState extends State<AddAccountScreen> {
  final _label = TextEditingController();
  final _bucket = TextEditingController();
  final _token = TextEditingController();
  bool _readOnly = false;
  bool _working = false;
  bool _showToken = false;
  String? _error;
  int _service = 0;

  @override
  void dispose() {
    _label.dispose();
    _bucket.dispose();
    _token.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    setState(() {
      _working = true;
      _error = null;
    });
    try {
      final who = await AppScope.read(context).addHf(label: _label.text, bucket: _bucket.text, token: _token.text, readOnly: _readOnly);
      if (!mounted) return;
      toast(context, 'Signed in as $who. Drive added.');
      Navigator.of(context).pop();
    } catch (e) {
      setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = MdColors.of(context);
    Widget field(String label, String hint, TextEditingController ctl, {bool secret = false, String? helper}) {
      return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(label, style: TextStyle(fontSize: 14, color: c.text)),
        const SizedBox(height: 6),
        TextField(
          controller: ctl,
          enabled: !_working,
          obscureText: secret && !_showToken,
          autocorrect: false,
          enableSuggestions: !secret,
          style: TextStyle(color: c.text),
          decoration: InputDecoration(
            hintText: hint,
            suffixIcon: secret
                ? IconButton(
                    icon: Icon(_showToken ? Icons.visibility_off_outlined : Icons.visibility_outlined, size: 20, color: c.textSecondary),
                    onPressed: () => setState(() => _showToken = !_showToken),
                  )
                : null,
          ),
        ),
        if (helper != null) ...[
          const SizedBox(height: 4),
          Text(helper, style: TextStyle(fontSize: 12, color: c.textTertiary)),
        ],
      ]);
    }

    return Scaffold(
      appBar: AppBar(title: const Text('Add drive')),
      body: ListView(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 32),
        children: [
          // service picker (segmented, Fluent style)
          Container(
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(color: c.card, borderRadius: BorderRadius.circular(8), border: Border.all(color: c.border)),
            child: Row(children: [
              for (final (i, label, color) in [(0, 'Hugging Face', MdColors.hf), (1, 'Telegram', MdColors.tg)])
                Expanded(
                  child: GestureDetector(
                    onTap: () => setState(() => _service = i),
                    child: AnimatedContainer(
                      duration: const Duration(milliseconds: 150),
                      height: 38,
                      decoration: BoxDecoration(color: _service == i ? c.accent : Colors.transparent, borderRadius: BorderRadius.circular(6)),
                      child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                        Container(width: 8, height: 8, decoration: BoxDecoration(color: color, shape: BoxShape.circle)),
                        const SizedBox(width: 8),
                        Text(label,
                            style: TextStyle(
                              color: _service == i ? c.accentText : c.text,
                              fontWeight: _service == i ? FontWeight.w600 : FontWeight.w400,
                            )),
                      ]),
                    ),
                  ),
                ),
            ]),
          ),
          const SizedBox(height: 16),
          if (_service == 1)
            MdCard(
              padding: const EdgeInsets.all(16),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Row(children: [
                  Icon(Icons.schedule, color: c.accent, size: 20),
                  const SizedBox(width: 8),
                  Text('Coming in the next version', style: TextStyle(fontWeight: FontWeight.w600, color: c.text)),
                ]),
                const SizedBox(height: 8),
                Text(
                  'Telegram drives need the MultiDrive Rust core on the phone (the same engine as the Windows app). '
                  'It is the next step of the mobile roadmap.',
                  style: TextStyle(color: c.textSecondary, height: 1.4),
                ),
              ]),
            )
          else ...[
            MdCard(
              padding: const EdgeInsets.all(16),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                field('Name', 'Shown in the app', _label),
                const SizedBox(height: 16),
                field('Bucket', 'owner/bucket', _bucket, helper: 'From huggingface.co/buckets/<owner>/<bucket>'),
                const SizedBox(height: 16),
                field('Access token', 'hf_...', _token,
                    secret: true, helper: 'huggingface.co/settings/tokens. Stored encrypted on this phone.'),
                const SizedBox(height: 8),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  value: _readOnly,
                  onChanged: _working ? null : (v) => setState(() => _readOnly = v),
                  title: Text('Read-only', style: TextStyle(color: c.text, fontSize: 14)),
                  subtitle: Text('Browse and open, never change the bucket.', style: TextStyle(color: c.textTertiary, fontSize: 12)),
                ),
              ]),
            ),
            if (_error != null) ...[
              const SizedBox(height: 12),
              Container(
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(
                  color: c.danger.withValues(alpha: 0.1),
                  borderRadius: BorderRadius.circular(6),
                  border: Border.all(color: c.danger.withValues(alpha: 0.35)),
                ),
                child: Row(children: [
                  Icon(Icons.error_outline, color: c.danger, size: 18),
                  const SizedBox(width: 10),
                  Expanded(child: Text(_error!, style: TextStyle(color: c.text))),
                ]),
              ),
            ],
            const SizedBox(height: 20),
            FilledButton(
              onPressed: _working ? null : _submit,
              child: _working
                  ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white))
                  : const Text('Add drive'),
            ),
          ],
        ],
      ),
    );
  }
}
