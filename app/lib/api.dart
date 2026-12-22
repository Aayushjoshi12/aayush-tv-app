import 'dart:async';
import 'dart:convert';
import 'package:http/http.dart' as http;

/// All backend base URLs in one place — upstreams rotate, keep them here.
class Api {
  static const minter = 'https://aayush-tv-minter.aayushjoshi592.workers.dev';
  static const cinemeta = 'https://v3-cinemeta.strem.io';
  static const vm = 'https://mret.balenshah.tech';
  static const holly = 'https://holly-resolver.aayushjoshi592.workers.dev';
  static const site = 'https://balenshah.tech';
  static const browserUa =
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 '
      '(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';

  static final _client = http.Client();

  static Future<dynamic> getJson(String url,
      {Duration timeout = const Duration(seconds: 25),
      Map<String, String>? headers}) async {
    final r = await _client
        .get(Uri.parse(url), headers: headers)
        .timeout(timeout);
    if (r.statusCode != 200) throw Exception('HTTP ${r.statusCode}');
    return jsonDecode(utf8.decode(r.bodyBytes));
  }

  static Future<String> getText(String url,
      {Duration timeout = const Duration(seconds: 25),
      Map<String, String>? headers}) async {
    final r = await _client
        .get(Uri.parse(url), headers: headers)
        .timeout(timeout);
    if (r.statusCode != 200) throw Exception('HTTP ${r.statusCode}');
    return utf8.decode(r.bodyBytes, allowMalformed: true);
  }

  static String q(String s) => Uri.encodeQueryComponent(s);
}

class Title {
  final String name;
  final String type; // movie | series
  final String year;
  final String? imdbId;
  final String? poster;
  final String? background;
  final String rating;
  final List<String> genres;
  final String? slug;
  final String? siteKey;

  Title({
    required this.name,
    this.type = 'movie',
    this.year = '',
    this.imdbId,
    this.poster,
    this.background,
    this.rating = '',
    this.genres = const [],
    this.slug,
    this.siteKey,
  });

  factory Title.fromMeta(Map m) => Title(
        name: (m['name'] ?? '').toString(),
        type: (m['type'] ?? 'movie').toString(),
        year: _year(m),
        imdbId: (m['imdb_id'] ?? m['id'])?.toString(),
        poster: m['poster']?.toString(),
        background: m['background']?.toString(),
        rating: (m['imdbRating'] ?? '').toString(),
        genres: ((m['genres'] as List?) ?? []).map((e) => '$e').toList(),
      );

  factory Title.fromCatalogItem(Map m) => Title(
        name: (m['title'] ?? m['name'] ?? '').toString(),
        type: (m['series'] == true) ? 'series' : 'movie',
        year: (m['year'] ?? '').toString(),
        poster: m['poster']?.toString(),
        slug: m['slug']?.toString(),
        siteKey: m['site']?.toString(),
      );

  static String _year(Map m) {
    final y = (m['year'] ?? '').toString();
    if (y.length >= 4) return y.substring(0, 4);
    final r = (m['releaseInfo'] ?? '').toString();
    return r.length >= 4 ? r.substring(0, 4) : '';
  }

  String get key => '${name.toLowerCase()}|$year';
}

class Detail {
  final Title title;
  final int? tmdbId;
  final String overview;
  final String runtime;
  final List<String> cast;
  final List<Map> episodes; // series videos[]
  Detail(this.title, this.tmdbId, this.overview, this.runtime, this.cast,
      this.episodes);
}

class PlaySource {
  final String url;
  final Map<String, String> headers;
  final String quality;
  PlaySource(this.url, {this.headers = const {}, this.quality = ''});
}

class MoviesApi {
  static Future<List<Title>> row(String catalog) async {
    final d = await Api.getJson(
        '${Api.minter}/api/resolve-movie?catalog=$catalog');
    return ((d['metas'] as List?) ?? [])
        .map((e) => Title.fromMeta(e as Map))
        .where((t) => t.name.isNotEmpty)
        .toList();
  }

  static Future<List<Title>> newRow() async {
    final d = await Api.getJson('${Api.minter}/modlist-new.json');
    final list = d is List ? d : (d['items'] as List? ?? []);
    return list
        .map((e) => Title.fromCatalogItem(e as Map))
        .where((t) => t.name.isNotEmpty)
        .toList();
  }

  static Future<List<Title>> search(String query) async {
    final results = <String, Title>{};
    Future<void> leg(Future<List<Title>> f) async {
      try {
        for (final t in await f) {
          results.putIfAbsent(t.key, () => t);
        }
      } catch (_) {}
    }

    await Future.wait([
      leg(() async {
        final d = await Api.getJson(
            '${Api.minter}/api/resolve-movie?dq=${Api.q(query)}');
        return ((d['items'] as List?) ?? [])
            .map((e) => Title.fromCatalogItem(e as Map))
            .toList();
      }()),
      for (final type in ['movie', 'series'])
        leg(() async {
          final d = await Api.getJson(
              '${Api.cinemeta}/catalog/$type/top/search=${Api.q(query)}.json');
          return ((d['metas'] as List?) ?? [])
              .map((e) => Title.fromMeta({...e as Map, 'type': type}))
              .toList();
        }()),
    ]);
    return results.values.where((t) => t.name.isNotEmpty).toList();
  }

  static String _norm(String s) =>
      s.toLowerCase().replaceAll(RegExp(r'[^a-z0-9 ]'), ' ').trim();

  /// Resolve a Title to full detail (needs IMDb id; search-match if missing).
  static Future<Detail?> detail(Title t) async {
    var imdb = t.imdbId;
    var type = t.type;
    if (imdb == null || !imdb.startsWith('tt')) {
      final found = await search(t.name);
      Title? best;
      for (final c in found) {
        if (c.imdbId == null) continue;
        if (_norm(c.name) != _norm(t.name)) continue;
        final cy = int.tryParse(c.year) ?? 0;
        final ty = int.tryParse(t.year) ?? 0;
        if (ty == 0 || (cy - ty).abs() <= 1) {
          best = c;
          break;
        }
      }
      if (best == null) return null;
      imdb = best.imdbId;
      type = best.type;
    }
    final d = await Api.getJson('${Api.cinemeta}/meta/$type/$imdb.json');
    final m = (d['meta'] as Map?) ?? {};
    final merged = Title(
      name: (m['name'] ?? t.name).toString(),
      type: type,
      year: Title._year(m).isNotEmpty ? Title._year(m) : t.year,
      imdbId: imdb,
      poster: m['poster']?.toString() ?? t.poster,
      background: m['background']?.toString() ?? t.background,
      rating: (m['imdbRating'] ?? t.rating).toString(),
      genres: ((m['genres'] as List?) ?? t.genres)
          .map((e) => '$e')
          .toList(),
      slug: t.slug,
      siteKey: t.siteKey,
    );
    return Detail(
      merged,
      (m['moviedb_id'] as num?)?.toInt(),
      (m['description'] ?? '').toString(),
      (m['runtime'] ?? '').toString(),
      ((m['cast'] as List?) ?? []).map((e) => '$e').toList(),
      ((m['videos'] as List?) ?? []).cast<Map>(),
    );
  }

  /// Download qualities: [{quality,size,downloadUrl}]
  static Future<List<Map>> downloadQualities(Title t) async {
    var url =
        '${Api.minter}/api/resolve-movie?dlall=${Api.q(t.name)}&year=${t.year}';
    if (t.slug != null && t.siteKey != null) {
      url += '&site=${Api.q(t.siteKey!)}&slug=${Api.q(t.slug!)}';
    }
    final d = await Api.getJson(url,
        timeout: const Duration(seconds: 40));
    if (d['noSource'] == true) return [];
    return ((d['qualities'] as List?) ?? []).cast<Map>();
  }
}

/// Watch servers. Each returns a playable source or null. UI labels them
/// Server 1..N in the order they succeed — never show upstream names.
class WatchApi {
  static const _ua = {'User-Agent': Api.browserUa};

  static Future<PlaySource?> server1(int tmdb, String type, int se, int ep) async {
    final t = type == 'series' ? 'tv' : 'movie';
    final body = await Api.getText(
        '${Api.minter}/api/resolve-movie?watch=$tmdb&type=$t&se=$se&ep=$ep&hevc=0',
        timeout: const Duration(seconds: 35));
    if (body.trimLeft().startsWith('#EXTM3U')) {
      // Manifest text: play via data URI is unreliable; use hevc manifest URL form.
      return PlaySource(
          '${Api.minter}/api/resolve-movie?watch=$tmdb&type=$t&se=$se&ep=$ep&hevc=1',
          headers: _ua);
    }
    final d = jsonDecode(body);
    if (d is Map && d['titanUrl'] != null) {
      // Plain UA, no Referer — browser headers get bot-challenged here.
      final s = await Api.getJson(d['titanUrl'].toString(),
          timeout: const Duration(seconds: 25),
          headers: {'User-Agent': 'Dart/3.0 (dart:io)'});
      final streams = (s['streams'] as List?) ?? [];
      if (streams.isNotEmpty) {
        return PlaySource((streams.first as Map)['url'].toString(),
            quality: '720p');
      }
    }
    return null;
  }

  static Future<PlaySource?> server2(int tmdb, String type, int se, int ep) async {
    final t = type == 'series' ? 'tv' : 'movie';
    final d = await Api.getJson(
        '${Api.vm}/nexus-api/nexus?tmdb=$tmdb&type=$t&se=$se&ep=$ep&list=1',
        timeout: const Duration(seconds: 35));
    final sources = (d['sources'] as List?) ?? [];
    for (final s in sources) {
      final m = s as Map;
      if (m['url'] != null) {
        return PlaySource(m['url'].toString(),
            headers: _ua, quality: (m['quality'] ?? '').toString());
      }
    }
    return null;
  }

  static Future<PlaySource?> server3(int tmdb, String type, int se, int ep) async {
    final t = type == 'series' ? 'tv' : 'movie';
    final url =
        '${Api.vm}/cinesrc-api/cinesrc?tmdb=$tmdb&type=$t&season=$se&episode=$ep&manifest=1';
    final body = await Api.getText(url,
        timeout: const Duration(seconds: 50));
    if (body.trimLeft().startsWith('#EXTM3U')) {
      return PlaySource(url, headers: _ua, quality: '1080p');
    }
    return null;
  }

  static Future<PlaySource?> server6(int tmdb, String type, int se, int ep) async {
    final t = type == 'series' ? 'tv' : 'movie';
    final d = await Api.getJson(
        '${Api.minter}/api/resolve-movie?astra=$tmdb&type=$t&se=$se&ep=$ep',
        timeout: const Duration(seconds: 35));
    final sources = (d['sources'] as List?) ?? [];
    if (sources.isNotEmpty) {
      final m = sources.first as Map;
      return PlaySource(m['url'].toString(),
          headers: _ua, quality: (m['quality'] ?? '').toString());
    }
    return null;
  }

  static Future<PlaySource?> server7(int tmdb, String type, int se, int ep) async {
    final t = type == 'series' ? 'tv' : 'movie';
    final url = '${Api.vm}/filix-api/filix?tmdb=$tmdb&type=$t&se=$se&ep=$ep';
    final body = await Api.getText(url,
        timeout: const Duration(seconds: 35));
    if (body.trimLeft().startsWith('#EXTM3U')) {
      return PlaySource(url, headers: _ua);
    }
    try {
      final d = jsonDecode(body);
      final sources = (d['sources'] as List?) ?? [];
      if (sources.isNotEmpty && (sources.first as Map)['url'] != null) {
        return PlaySource((sources.first as Map)['url'].toString(),
            headers: _ua);
      }
    } catch (_) {}
    return null;
  }

  static Future<PlaySource?> server8(Title t) async {
    if (t.type == 'series') return null;
    final d = await Api.getJson(
        '${Api.holly}/?holly=${Api.q(t.name)}&year=${t.year}&imdb=${t.imdbId ?? ''}',
        timeout: const Duration(seconds: 35));
    if (d['ok'] == true && d['hls'] != null) {
      return PlaySource(d['hls'].toString(),
          headers: _ua, quality: '${d['quality'] ?? ''}p');
    }
    return null;
  }

  /// Race all native servers; yields each success as it arrives.
  static Stream<PlaySource> race(Detail d, int se, int ep) async* {
    final tmdb = d.tmdbId;
    if (tmdb == null) return;
    final type = d.title.type;
    final futures = <Future<PlaySource?>>[
      server3(tmdb, type, se, ep),
      server1(tmdb, type, se, ep),
      server8(d.title),
      server2(tmdb, type, se, ep),
      server6(tmdb, type, se, ep),
      server7(tmdb, type, se, ep),
    ].map((f) => f.catchError((_) => null)).toList();
    final pending = futures.toSet();
    while (pending.isNotEmpty) {
      final done = await Future.any(
          pending.map((f) => f.then((v) => MapEntry(f, v))));
      pending.remove(done.key);
      if (done.value != null) yield done.value!;
    }
  }
}

class Channel {
  final String id, name;
  final String? logo;
  Channel(this.id, this.name, this.logo);
}

class ChannelsApi {
  static Future<List<Channel>> list() async {
    final d = await Api.getJson('${Api.site}/channels-cache.json?v=2');
    return ((d['channels'] as List?) ?? [])
        .map((e) => Channel('${(e as Map)['id']}', '${e['name']}',
            e['logo']?.toString()))
        .toList();
  }

  static Future<PlaySource?> play(Channel c) async {
    final d = await Api.getJson('${Api.minter}/api/stream?id=${c.id}');
    if (d['url'] != null) {
      return PlaySource(d['url'].toString(),
          headers: {'User-Agent': Api.browserUa});
    }
    return null;
  }
}

class SportsApi {
  static Future<List<Map>> featured() async {
    try {
      final d = await Api.getJson(
          '${Api.minter}/api/onexbet?mode=featured',
          timeout: const Duration(seconds: 20));
      return ((d['games'] as List?) ?? []).cast<Map>();
    } catch (_) {
      final d = await Api.getJson('${Api.vm}/onexbet-api/featured',
          timeout: const Duration(seconds: 20));
      return ((d['games'] as List?) ?? []).cast<Map>();
    }
  }

  static Future<List<Map>> matches() async {
    final d = await Api.getJson(
        '${Api.minter}/api/sources?list=1&limit=600',
        timeout: const Duration(seconds: 30));
    return ((d['matches'] as List?) ?? []).cast<Map>();
  }

  static const _nativeKinds = {
    'hls', 'dash', 'cdnlivetv', 'livetv', 'bintv', 'taifood', 'zico',
    'tvapp', 'footybite',
  };

  static List<Map> nativeSources(Map match) =>
      ((match['sources'] as List?) ?? [])
          .cast<Map>()
          .where((s) => _nativeKinds.contains(s['kind']))
          .toList();

  static Future<PlaySource?> resolve(Map source) async {
    final kind = '${source['kind']}';
    final ref = '${source['ref']}';
    if (kind == 'hls' || kind == 'dash') {
      return PlaySource(ref, headers: {'User-Agent': Api.browserUa});
    }
    if (kind == 'tvapp') {
      return PlaySource('${Api.vm}/tvapp-api/stream?id=${Api.q(ref)}',
          headers: {'User-Agent': Api.browserUa});
    }
    if (kind == 'footybite') {
      return PlaySource('${Api.vm}/fb-api/playlist?id=${Api.q(ref)}',
          headers: {'User-Agent': Api.browserUa});
    }
    final d = await Api.getJson(
        '${Api.minter}/api/sources?resolve=1&kind=$kind&ref=${Api.q(ref)}',
        timeout: const Duration(seconds: 30));
    if ((d['kind'] == 'hls' || d['kind'] == 'dash') && d['url'] != null) {
      return PlaySource(d['url'].toString(),
          headers: {'User-Agent': Api.browserUa});
    }
    return null;
  }
}
