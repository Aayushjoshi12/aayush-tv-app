import 'package:flutter/material.dart';
import 'package:media_kit/media_kit.dart';
import 'package:media_kit_video/media_kit_video.dart';
import 'api.dart';

/// Native player screen (libmpv via media_kit): HLS/DASH/MP4, fullscreen,
/// seek, quality from manifest. Server buttons switch sources.
class PlayerScreen extends StatefulWidget {
  final String title;
  final List<PlaySource> sources;
  final int initial;
  const PlayerScreen(
      {super.key,
      required this.title,
      required this.sources,
      this.initial = 0});

  @override
  State<PlayerScreen> createState() => _PlayerScreenState();
}

class _PlayerScreenState extends State<PlayerScreen> {
  late final Player _player = Player();
  late final VideoController _controller = VideoController(_player);
  late int _current = widget.initial;
  String? _error;

  @override
  void initState() {
    super.initState();
    _player.stream.error.listen((e) {
      if (mounted && e.isNotEmpty) {
        setState(() => _error = 'This server failed — try another server.');
      }
    });
    _open(_current);
  }

  Future<void> _open(int i) async {
    setState(() {
      _current = i;
      _error = null;
    });
    final s = widget.sources[i];
    await _player.open(Media(s.url, httpHeaders: s.headers));
  }

  @override
  void dispose() {
    _player.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(
        backgroundColor: Colors.black,
        title: Text(widget.title,
            maxLines: 1, overflow: TextOverflow.ellipsis),
      ),
      body: Column(
        children: [
          Expanded(
            child: Stack(
              children: [
                Center(
                  child: AspectRatio(
                    aspectRatio: 16 / 9,
                    child: Video(controller: _controller),
                  ),
                ),
                if (_error != null)
                  Positioned(
                    left: 16,
                    right: 16,
                    bottom: 16,
                    child: Container(
                      padding: const EdgeInsets.all(12),
                      decoration: BoxDecoration(
                        color: Colors.black87,
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Text(_error!,
                          style: const TextStyle(color: Colors.white)),
                    ),
                  ),
              ],
            ),
          ),
          if (widget.sources.length > 1)
            Padding(
              padding: const EdgeInsets.all(12),
              child: Wrap(
                spacing: 8,
                children: [
                  for (var i = 0; i < widget.sources.length; i++)
                    ChoiceChip(
                      label: Text(
                          'Server ${i + 1}${widget.sources[i].quality.isNotEmpty ? ' · ${widget.sources[i].quality}' : ''}'),
                      selected: i == _current,
                      onSelected: (_) => _open(i),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
