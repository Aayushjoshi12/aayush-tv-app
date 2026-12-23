import 'dart:async';
import 'package:flutter/material.dart' hide Title;
import 'package:media_kit/media_kit.dart';
import 'package:url_launcher/url_launcher.dart';
import 'api.dart';
import 'channels.dart';
import 'player.dart';

const bg = Color(0xFF050508);
const surface = Color(0xFF121218);
const accent = Color(0xFFFF5252);

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  MediaKit.ensureInitialized();
  runApp(const AayushTvApp());
}

class AayushTvApp extends StatelessWidget {
  const AayushTvApp({super.key});
  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Aayush TV',
      debugShowCheckedModeBanner: false,
      theme: ThemeData.dark(useMaterial3: true).copyWith(
        scaffoldBackgroundColor: bg,
        colorScheme: const ColorScheme.dark(
            primary: accent, surface: surface),
        appBarTheme: const AppBarTheme(backgroundColor: bg, elevation: 0),
        chipTheme: ChipThemeData(
          backgroundColor: surface,
          selectedColor: accent,
          labelStyle: const TextStyle(color: Colors.white),
        ),
      ),
      home: const Shell(),
    );
  }
}

class Shell extends StatefulWidget {
  const Shell({super.key});
  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int _tab = 0;
  static const _pages = [
    HomePage(),
    MoviesPage(),
    ChannelsPage(),
    SportsPage(),
  ];
  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.of(context).size.width > 800;
    return Scaffold(
      appBar: AppBar(
        title: const Row(children: [
          Icon(Icons.play_circle_fill, color: accent),
          SizedBox(width: 8),
          Text('Aayush TV',
              style: TextStyle(fontWeight: FontWeight.bold)),
        ]),
      ),
      body: Row(children: [
        if (wide)
          NavigationRail(
            backgroundColor: bg,
            selectedIndex: _tab,
            onDestinationSelected: (i) => setState(() => _tab = i),
            destinations: const [
              NavigationRailDestination(
                  icon: Icon(Icons.home), label: Text('Home')),
              NavigationRailDestination(
                  icon: Icon(Icons.movie), label: Text('Movies')),
              NavigationRailDestination(
                  icon: Icon(Icons.live_tv), label: Text('Channels')),
              NavigationRailDestination(
                  icon: Icon(Icons.sports_soccer), label: Text('Live')),
            ],
          ),
        Expanded(child: IndexedStack(index: _tab, children: _pages)),
      ]),
      bottomNavigationBar: wide
          ? null
          : NavigationBar(
              backgroundColor: surface,
              selectedIndex: _tab,
              onDestinationSelected: (i) => setState(() => _tab = i),
              destinations: const [
                NavigationDestination(icon: Icon(Icons.home), label: 'Home'),
                NavigationDestination(
                    icon: Icon(Icons.movie), label: 'Movies'),
                NavigationDestination(
                    icon: Icon(Icons.live_tv), label: 'Channels'),
                NavigationDestination(
                    icon: Icon(Icons.sports_soccer), label: 'Live'),
              ],
            ),
    );
  }
}

void openDetail(BuildContext context, Title t) {
  Navigator.of(context)
      .push(MaterialPageRoute(builder: (_) => DetailPage(title: t)));
}

class Poster extends StatelessWidget {
  final Title title;
  final double width;
  const Poster({super.key, required this.title, this.width = 130});
  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTap: () => openDetail(context, title),
      child: SizedBox(
        width: width,
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(10),
            child: AspectRatio(
              aspectRatio: 2 / 3,
              child: title.poster == null
                  ? Container(
                      color: surface,
                      child: const Icon(Icons.movie, size: 40))
                  : Image.network(title.poster!,
                      fit: BoxFit.cover,
                      errorBuilder: (_, __, ___) => Container(
                          color: surface,
                          child: const Icon(Icons.movie, size: 40))),
            ),
          ),
          const SizedBox(height: 6),
          Text(title.name,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 13)),
          Text(
              <String>[title.year, if (title.rating.isNotEmpty) '★ ${title.rating}']
                  .where((s) => s.isNotEmpty)
                  .join(' · '),
              style: const TextStyle(fontSize: 11, color: Colors.white54)),
        ]),
      ),
    );
  }
}

class RowSection extends StatelessWidget {
  final String heading;
  final Future<List<Title>> future;
  const RowSection({super.key, required this.heading, required this.future});
  @override
  Widget build(BuildContext context) {
    return FutureBuilder<List<Title>>(
      future: future,
      builder: (context, snap) {
        if (snap.connectionState != ConnectionState.done) {
          return const SizedBox(
              height: 120, child: Center(child: CircularProgressIndicator()));
        }
        final items = snap.data ?? [];
        if (items.isEmpty) return const SizedBox.shrink();
        return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 18, 16, 10),
            child: Text(heading,
                style: const TextStyle(
                    fontSize: 18, fontWeight: FontWeight.bold)),
          ),
          SizedBox(
            height: 240,
            child: ListView.separated(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 16),
              itemCount: items.length,
              separatorBuilder: (_, __) => const SizedBox(width: 12),
              itemBuilder: (_, i) => Poster(title: items[i]),
            ),
          ),
        ]);
      },
    );
  }
}

class HomePage extends StatelessWidget {
  const HomePage({super.key});
  @override
  Widget build(BuildContext context) {
    return ListView(children: [
      RowSection(heading: 'Trending Movies', future: MoviesApi.row('popular')),
      RowSection(heading: 'New on Aayush TV', future: MoviesApi.newRow()),
      RowSection(heading: 'Top Rated TV Shows', future: MoviesApi.row('series-top')),
      RowSection(heading: 'Top Movies', future: MoviesApi.row('movie-top')),
      const SizedBox(height: 24),
    ]);
  }
}

class MoviesPage extends StatefulWidget {
  const MoviesPage({super.key});
  @override
  State<MoviesPage> createState() => _MoviesPageState();
}

class _MoviesPageState extends State<MoviesPage> {
  final _controller = TextEditingController();
  Timer? _debounce;
  Future<List<Title>>? _results;

  void _onChanged(String q) {
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 450), () {
      setState(() {
        _results = q.trim().length < 2
            ? null
            : MoviesApi.search(q.trim());
      });
    });
  }

  @override
  Widget build(BuildContext context) {
    return Column(children: [
      Padding(
        padding: const EdgeInsets.all(16),
        child: TextField(
          controller: _controller,
          onChanged: _onChanged,
          decoration: InputDecoration(
            hintText: 'Search movies & shows…',
            prefixIcon: const Icon(Icons.search),
            filled: true,
            fillColor: surface,
            border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(12),
                borderSide: BorderSide.none),
          ),
        ),
      ),
      Expanded(
        child: _results == null
            ? ListView(children: [
                RowSection(
                    heading: 'Trending', future: MoviesApi.row('popular')),
                RowSection(
                    heading: 'Top Movies', future: MoviesApi.row('movie-top')),
              ])
            : FutureBuilder<List<Title>>(
                future: _results,
                builder: (context, snap) {
                  if (snap.connectionState != ConnectionState.done) {
                    return const Center(child: CircularProgressIndicator());
                  }
                  final items = snap.data ?? [];
                  if (items.isEmpty) {
                    return const Center(child: Text('No results'));
                  }
                  return GridView.builder(
                    padding: const EdgeInsets.all(16),
                    gridDelegate:
                        const SliverGridDelegateWithMaxCrossAxisExtent(
                      maxCrossAxisExtent: 160,
                      mainAxisExtent: 265,
                      crossAxisSpacing: 12,
                      mainAxisSpacing: 12,
                    ),
                    itemCount: items.length,
                    itemBuilder: (_, i) =>
                        Poster(title: items[i], width: 150),
                  );
                },
              ),
      ),
    ]);
  }
}

class DetailPage extends StatefulWidget {
  final Title title;
  const DetailPage({super.key, required this.title});
  @override
  State<DetailPage> createState() => _DetailPageState();
}

class _DetailPageState extends State<DetailPage> {
  late final Future<Detail?> _detail = MoviesApi.detail(widget.title);
  int _season = 1;
  int _episode = 1;
  bool _busy = false;
  String? _status;

  Future<void> _watch(Detail d) async {
    setState(() {
      _busy = true;
      _status = 'Finding a server…';
    });
    final sources = <PlaySource>[];
    try {
      await for (final s in WatchApi.race(d, _season, _episode)) {
        sources.add(s);
        if (sources.length == 1 && mounted) {
          // Play first success immediately; keep collecting in background
          // is complex across routes — collect up to a short window instead.
          setState(() => _status = 'Server found, checking more…');
          await Future.delayed(const Duration(seconds: 3));
          break;
        }
      }
    } catch (_) {}
    if (!mounted) return;
    setState(() => _busy = false);
    if (sources.isEmpty) {
      setState(() => _status =
          'No server available for this title right now. Try Download.');
      return;
    }
    setState(() => _status = null);
    final label = d.title.type == 'series'
        ? '${d.title.name} S$_season E$_episode'
        : d.title.name;
    await Navigator.of(context).push(MaterialPageRoute(
        builder: (_) => PlayerScreen(title: label, sources: sources)));
  }

  Future<void> _download(Title t) async {
    setState(() {
      _busy = true;
      _status = 'Loading download qualities…';
    });
    List<Map> qualities = [];
    try {
      qualities = await MoviesApi.downloadQualities(t);
    } catch (_) {}
    if (!mounted) return;
    setState(() {
      _busy = false;
      _status = null;
    });
    if (qualities.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
          content: Text('No download available for this title.')));
      return;
    }
    qualities.sort((a, b) =>
        '${b['quality']}'.compareTo('${a['quality']}'));
    await showModalBottomSheet(
      context: context,
      backgroundColor: surface,
      builder: (sheetContext) => ListView(
        shrinkWrap: true,
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: Text('Download quality',
                style:
                    TextStyle(fontSize: 17, fontWeight: FontWeight.bold)),
          ),
          for (final q in qualities)
            ListTile(
              leading: const Icon(Icons.download, color: accent),
              title: Text('${q['quality']}'),
              subtitle: Text('${q['size'] ?? ''}'),
              onTap: () async {
                Navigator.of(sheetContext).pop();
                final url = Uri.parse('${q['downloadUrl']}');
                await launchUrl(url, mode: LaunchMode.externalApplication);
              },
            ),
          const SizedBox(height: 12),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(widget.title.name)),
      body: FutureBuilder<Detail?>(
        future: _detail,
        builder: (context, snap) {
          if (snap.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          final d = snap.data;
          final t = d?.title ?? widget.title;
          final seasons = <int>{
            for (final e in d?.episodes ?? <Map>[])
              (e['season'] as num?)?.toInt() ?? 1
          }.toList()
            ..sort();
          final episodes = (d?.episodes ?? <Map>[])
              .where((e) => ((e['season'] as num?)?.toInt() ?? 1) == _season)
              .toList();
          return ListView(children: [
            if (t.background != null)
              Image.network(t.background!,
                  height: 220,
                  width: double.infinity,
                  fit: BoxFit.cover,
                  errorBuilder: (_, __, ___) => const SizedBox.shrink()),
            Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(t.name,
                        style: const TextStyle(
                            fontSize: 24, fontWeight: FontWeight.bold)),
                    const SizedBox(height: 6),
                    Text(
                        <String>[
                          t.year,
                          if (t.rating.isNotEmpty) '★ ${t.rating}',
                          d?.runtime ?? '',
                          t.genres.join(', '),
                        ].where((s) => s.isNotEmpty).join(' · '),
                        style: const TextStyle(color: Colors.white60)),
                    if ((d?.overview ?? '').isNotEmpty) ...[
                      const SizedBox(height: 12),
                      Text(d!.overview,
                          style: const TextStyle(height: 1.45)),
                    ],
                    if ((d?.cast ?? []).isNotEmpty) ...[
                      const SizedBox(height: 10),
                      Text('Cast: ${d!.cast.take(6).join(', ')}',
                          style: const TextStyle(color: Colors.white60)),
                    ],
                    if (t.type == 'series' && seasons.isNotEmpty) ...[
                      const SizedBox(height: 16),
                      Wrap(spacing: 8, children: [
                        for (final s in seasons)
                          ChoiceChip(
                            label: Text('Season $s'),
                            selected: s == _season,
                            onSelected: (_) => setState(() {
                              _season = s;
                              _episode = 1;
                            }),
                          ),
                      ]),
                      const SizedBox(height: 10),
                      Wrap(spacing: 8, runSpacing: 8, children: [
                        for (final e in episodes)
                          ChoiceChip(
                            label: Text(
                                'E${(e['episode'] as num?)?.toInt() ?? ''}'),
                            selected:
                                ((e['episode'] as num?)?.toInt() ?? 0) ==
                                    _episode,
                            onSelected: (_) => setState(() => _episode =
                                (e['episode'] as num?)?.toInt() ?? 1),
                          ),
                      ]),
                    ],
                    const SizedBox(height: 20),
                    Row(children: [
                      Expanded(
                        child: FilledButton.icon(
                          style: FilledButton.styleFrom(
                              backgroundColor: accent,
                              padding:
                                  const EdgeInsets.symmetric(vertical: 14)),
                          onPressed:
                              _busy || d?.tmdbId == null ? null : () => _watch(d!),
                          icon: const Icon(Icons.play_arrow),
                          label: const Text('Watch'),
                        ),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: OutlinedButton.icon(
                          style: OutlinedButton.styleFrom(
                              padding:
                                  const EdgeInsets.symmetric(vertical: 14)),
                          onPressed: _busy ? null : () => _download(t),
                          icon: const Icon(Icons.download),
                          label: const Text('Download'),
                        ),
                      ),
                    ]),
                    if (_busy) ...[
                      const SizedBox(height: 16),
                      const LinearProgressIndicator(color: accent),
                    ],
                    if (_status != null) ...[
                      const SizedBox(height: 12),
                      Text(_status!,
                          style: const TextStyle(color: Colors.white70)),
                    ],
                  ]),
            ),
          ]);
        },
      ),
    );
  }
}

class ChannelsPage extends StatefulWidget {
  const ChannelsPage({super.key});
  @override
  State<ChannelsPage> createState() => _ChannelsPageState();
}

class _ChannelsPageState extends State<ChannelsPage> {
  List<ChannelGroup>? _all;
  String? _error;
  String _query = '';
  String _cat = channelCats[0];
  int _show = 80;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final list = await ChannelsApi.list();
      if (!mounted) return;
      setState(() {
        _all = list;
        _error = null;
      });
      // Settle official-live tiles (Checking -> Live/Offline),
      // then online-first re-sort applies.
      for (final g in list.where((g) => g.ytKey.isNotEmpty)) {
        ChannelsApi.probeYt(g).then((_) {
          if (mounted) setState(() {});
        });
      }
    } catch (_) {
      if (mounted) setState(() => _error = 'Channels failed to load.');
    }
  }

  Future<void> _play(ChannelGroup g) async {
    if (g.offline) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(
          content: Text('${displayChannelName(g.name)} is offline right now.')));
      return;
    }
    showDialog(
      context: context,
      barrierDismissible: false,
      builder: (_) => const Center(child: CircularProgressIndicator()),
    );
    final sources = await ChannelsApi.play(g);
    if (!mounted) return;
    Navigator.of(context).pop();
    if (sources.isEmpty) {
      // Official-live only: open the verified live video externally.
      if (g.ytVideoId != null) {
        await launchUrl(
            Uri.parse('https://www.youtube.com/watch?v=${g.ytVideoId}'),
            mode: LaunchMode.externalApplication);
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(
          content:
              Text('${displayChannelName(g.name)} is not playable right now.')));
      return;
    }
    await Navigator.of(context).push(MaterialPageRoute(
        builder: (_) => PlayerScreen(
            title: displayChannelName(g.name), sources: sources)));
  }

  List<ChannelGroup> get _filtered {
    var q = _query.trim().toLowerCase();
    const aliases = {'epl': 'premierleague', 'ucl': 'championsleague'};
    q = aliases[q] ?? q;
    final qNorm = q.replaceAll(RegExp(r'[^a-z0-9]'), '');
    final list = (_all ?? []).where((g) {
      if (_cat != channelCats[0] && !g.cats.contains(_cat)) return false;
      if (q.isEmpty) return true;
      final hay =
          '${g.name} ${g.cats.join(' ')} ${g.variants.map((v) => v.name).join(' ')}'
              .toLowerCase();
      return hay.contains(q) ||
          (qNorm.isNotEmpty &&
              hay.replaceAll(RegExp(r'[^a-z0-9]'), '').contains(qNorm));
    }).toList();
    // Online first, checking middle, offline last — All, every
    // category and search (same as site).
    final baseIndex = {for (var i = 0; i < list.length; i++) list[i]: i};
    list.sort((a, b) {
      final t = a.tier - b.tier;
      if (t != 0) return t;
      if (q.isEmpty) return baseIndex[a]! - baseIndex[b]!;
      int rank(ChannelGroup g) {
        final n = g.name.toLowerCase();
        return n == q
            ? 0
            : n.startsWith(q)
                ? 1
                : n.replaceAll(RegExp(r'[^a-z0-9]'), '').startsWith(qNorm)
                    ? 2
                    : 3;
      }

      final r = rank(a) - rank(b);
      return r != 0 ? r : a.name.compareTo(b.name);
    });
    return list;
  }

  @override
  Widget build(BuildContext context) {
    final all = _all;
    final list = _filtered;
    final offline = list.where((g) => g.offline).length;
    return Column(children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
        child: TextField(
          onChanged: (v) => setState(() {
            _query = v;
            _show = 80;
          }),
          decoration: InputDecoration(
            hintText: 'Search channels…',
            prefixIcon: const Icon(Icons.search),
            filled: true,
            fillColor: surface,
            border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(12),
                borderSide: BorderSide.none),
          ),
        ),
      ),
      SizedBox(
        height: 44,
        child: ListView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          children: [
            for (final c in channelCats)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: ChoiceChip(
                  label: Text(all == null
                      ? c
                      : '$c (${c == channelCats[0] ? all.length : all.where((g) => g.cats.contains(c)).length})'),
                  selected: _cat == c,
                  onSelected: (_) => setState(() {
                    _cat = c;
                    _show = 80;
                  }),
                ),
              ),
          ],
        ),
      ),
      Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
        child: Align(
          alignment: Alignment.centerLeft,
          child: Text(
            all == null
                ? (_error ?? 'Loading channels…')
                : '${list.length} channels${offline > 0 ? ' · $offline offline' : ''}',
            style: const TextStyle(color: Colors.white54, fontSize: 12),
          ),
        ),
      ),
      Expanded(
        child: all == null
            ? Center(
                child: _error == null
                    ? const CircularProgressIndicator()
                    : TextButton(onPressed: _load, child: const Text('Retry')))
            : list.isEmpty
                ? const Center(child: Text('No channels found'))
                : GridView.builder(
                    padding: const EdgeInsets.all(16),
                    gridDelegate:
                        const SliverGridDelegateWithMaxCrossAxisExtent(
                      maxCrossAxisExtent: 170,
                      mainAxisExtent: 140,
                      crossAxisSpacing: 12,
                      mainAxisSpacing: 12,
                    ),
                    itemCount:
                        list.length > _show ? _show + 1 : list.length,
                    itemBuilder: (_, i) {
                      if (i >= _show) {
                        return InkWell(
                          onTap: () => setState(() => _show += 160),
                          borderRadius: BorderRadius.circular(12),
                          child: Container(
                            decoration: BoxDecoration(
                                color: surface,
                                borderRadius: BorderRadius.circular(12)),
                            alignment: Alignment.center,
                            child: Text(
                                'Show more\n(${list.length - _show} more)',
                                textAlign: TextAlign.center),
                          ),
                        );
                      }
                      final g = list[i];
                      return InkWell(
                        onTap: () => _play(g),
                        borderRadius: BorderRadius.circular(12),
                        child: Container(
                          decoration: BoxDecoration(
                              color: surface,
                              borderRadius: BorderRadius.circular(12)),
                          padding: const EdgeInsets.all(10),
                          child: Column(children: [
                            Expanded(
                              child: g.logo.isEmpty
                                  ? const Icon(Icons.live_tv, size: 36)
                                  : Image.network(g.logo,
                                      fit: BoxFit.contain,
                                      errorBuilder: (_, __, ___) =>
                                          const Icon(Icons.live_tv,
                                              size: 36)),
                            ),
                            const SizedBox(height: 6),
                            Text(displayChannelName(g.name),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(fontSize: 13)),
                            Text(
                              g.offline
                                  ? 'Offline'
                                  : g.tier == 1
                                      ? 'Checking'
                                      : g.variants.length > 1
                                          ? '${g.variants.length} servers'
                                          : 'Live',
                              style: TextStyle(
                                  fontSize: 11,
                                  color: g.offline
                                      ? const Color(0xFFFF8A8A)
                                      : Colors.white54),
                            ),
                          ]),
                        ),
                      );
                    },
                  ),
      ),
    ]);
  }
}

class SportsPage extends StatefulWidget {
  const SportsPage({super.key});
  @override
  State<SportsPage> createState() => _SportsPageState();
}

class _SportsPageState extends State<SportsPage> {
  late Future<List<Map>> _featured = SportsApi.featured();
  late Future<List<Map>> _matches = SportsApi.matches();

  void _refresh() => setState(() {
        _featured = SportsApi.featured();
        _matches = SportsApi.matches();
      });

  String _norm(String s) =>
      s.toLowerCase().replaceAll(RegExp(r'[^a-z0-9 ]'), ' ').trim();

  Future<void> _watchMatch(Map match) async {
    final sources = SportsApi.nativeSources(match);
    if (sources.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
          content: Text('No playable server for this match in the app.')));
      return;
    }
    showDialog(
      context: context,
      barrierDismissible: false,
      builder: (_) => const Center(child: CircularProgressIndicator()),
    );
    final resolved = <PlaySource>[];
    for (final s in sources.take(4)) {
      try {
        final r = await SportsApi.resolve(s);
        if (r != null) resolved.add(r);
      } catch (_) {}
      if (resolved.isNotEmpty) break;
    }
    if (!mounted) return;
    Navigator.of(context).pop();
    if (resolved.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
          content: Text('Servers failed for this match. Try again.')));
      return;
    }
    await Navigator.of(context).push(MaterialPageRoute(
        builder: (_) => PlayerScreen(
            title: '${match['home']} vs ${match['away']}',
            sources: resolved)));
  }

  @override
  Widget build(BuildContext context) {
    return RefreshIndicator(
      onRefresh: () async => _refresh(),
      child: ListView(children: [
        const Padding(
          padding: EdgeInsets.fromLTRB(16, 18, 16, 10),
          child: Text('Live Now',
              style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold)),
        ),
        FutureBuilder<List<Map>>(
          future: _featured,
          builder: (context, snap) {
            if (snap.connectionState != ConnectionState.done) {
              return const SizedBox(
                  height: 100,
                  child: Center(child: CircularProgressIndicator()));
            }
            final games = snap.data ?? [];
            if (games.isEmpty) {
              return const Padding(
                  padding: EdgeInsets.all(16),
                  child: Text('No featured live games right now.'));
            }
            return Column(children: [
              for (final g in games)
                Card(
                  color: surface,
                  margin:
                      const EdgeInsets.symmetric(horizontal: 16, vertical: 5),
                  child: ListTile(
                    title: Text('${g['home']} vs ${g['away']}'),
                    subtitle: Text(
                        '${g['league'] ?? ''} · ${g['status'] ?? ''} ${g['clock'] ?? ''}'),
                    trailing: Text(
                        '${g['homeScore'] ?? ''} - ${g['awayScore'] ?? ''}',
                        style: const TextStyle(
                            fontWeight: FontWeight.bold, color: accent)),
                  ),
                ),
            ]);
          },
        ),
        const Padding(
          padding: EdgeInsets.fromLTRB(16, 18, 16, 10),
          child: Text('Watch Live Matches',
              style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold)),
        ),
        FutureBuilder<List<Map>>(
          future: _matches,
          builder: (context, snap) {
            if (snap.connectionState != ConnectionState.done) {
              return const SizedBox(
                  height: 100,
                  child: Center(child: CircularProgressIndicator()));
            }
            final matches = (snap.data ?? [])
                .where((m) => SportsApi.nativeSources(m).isNotEmpty)
                .toList();
            if (matches.isEmpty) {
              return const Padding(
                  padding: EdgeInsets.all(16),
                  child: Text('No playable live matches right now.'));
            }
            // Live first, dedupe by teams.
            final seen = <String>{};
            final deduped = <Map>[];
            for (final m in matches) {
              final k = '${_norm('${m['home']}')}|${_norm('${m['away']}')}';
              if (seen.add(k)) deduped.add(m);
            }
            deduped.sort((a, b) =>
                ('${b['status']}' == 'live' ? 1 : 0) -
                ('${a['status']}' == 'live' ? 1 : 0));
            return Column(children: [
              for (final m in deduped.take(80))
                Card(
                  color: surface,
                  margin:
                      const EdgeInsets.symmetric(horizontal: 16, vertical: 5),
                  child: ListTile(
                    leading: Icon(
                        '${m['status']}' == 'live'
                            ? Icons.fiber_manual_record
                            : Icons.schedule,
                        color: '${m['status']}' == 'live'
                            ? accent
                            : Colors.white38,
                        size: 14),
                    title: Text('${m['home']} vs ${m['away']}'),
                    subtitle:
                        Text('${m['league'] ?? ''} · ${m['sport'] ?? ''}'),
                    trailing: const Icon(Icons.play_arrow, color: accent),
                    onTap: () => _watchMatch(m),
                  ),
                ),
            ]);
          },
        ),
        const SizedBox(height: 24),
      ]),
    );
  }
}
