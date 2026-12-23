import 'dart:convert';

import 'package:flutter/services.dart' show rootBundle;

import 'api.dart';

/// Channels ported from the site (channels.html, 22-23 Dec 2026):
/// regular snapshot + indie NP playlist + India/Nepal health-checked
/// list + Samsung TV Plus India + Premium (native-first resolver) +
/// free direct. Same merge/group/category/online-first rules as the
/// site. No source names are ever shown — Server 1..N only.
class ChannelVariant {
  final String id;
  final String name;
  final String logo;
  final String source; // regular | indie | premium | free
  final String? url;
  final List<String> altUrls;
  final String? key; // premium resolver key
  ChannelVariant(this.id, this.name, this.logo, this.source,
      {this.url, List<String>? altUrls, this.key})
      : altUrls = altUrls ?? [];
}

class ChannelGroup {
  final String name;
  final String logo;
  final String category;
  final Set<String> cats;
  final List<ChannelVariant> variants;
  int tier = 0; // 0 online, 1 checking (official-live), 2 offline
  String ytKey = '';
  String? ytVideoId;
  ChannelGroup(this.name, this.logo, this.category, this.cats, this.variants);
  bool get offline => tier == 2;
}

const channelCats = [
  '📋 All Channels',
  '⭐ Premium',
  '🇳🇵 Nepali TV',
  '📰 News',
  '🎭 Entertainment',
  '🎬 Movies',
  '🏏 Sports',
  '🧸 Kids',
  '🎵 Music',
  '🌿 Discovery',
  '🕉 Religious',
  '🌍 International',
  '📺 Other',
];
const premiumCat = '⭐ Premium';

const _ytLive = {
  'kantipur': 'kantipurtvhd',
  'ap1': 'ap1hdtelevision',
  'himalayatv': 'himalayatvnepal',
  'nepaltv': 'nepaltelevision',
  'primetimes': 'PrimeTelevisionHD',
  'image': 'imagetvchannel',
  'avenues': 'avenueskhabar',
  'mountaintv': 'mountaintvofficial',
  'news24': 'news24tvchannel',
  'sagarmatha': 'sagarmathatvnepal',
  'janata': 'janatatelevisionn',
  'ntvnews': 'ntvnewsnepal',
  'ntvplus': 'ntvplusnepal',
  'galaxy4k': 'galaxy4k',
  'kantipurmax': 'kantipurmaxhd',
  'yohotv': 'yohotv',
  'businessplus': 'businessplustelevision3224',
  'global': 'globaltvhd',
};

const _deadUrls = [
  'streaming.tvnepal.com:19360/',
  'truestreamz.com/broadcaster/INDIGENOUS',
  'ktvmax2025/',
  '103.148.210.190:8000/',
  'ktvhdsg.ekantipur.com:8443/high_quality_85840165/',
];

String cleanChannelName(String name) => name
    .replaceAll('Telivision', 'Television')
    .replaceAll('Indegenous', 'Indigenous')
    .replaceAll('Sahara Shamay', 'Sahara Samaya');

String displayChannelName(String name) => name
    .replaceAll(
        RegExp(r'\s*[\(\[](?:1080p|720p|576p|480p|360p|4k|uhd|fhd|hd|sd|geo-blocked)[\)\]]',
            caseSensitive: false),
        '')
    .replaceAll(RegExp(r'\s{2,}'), ' ')
    .trim();

String _norm(String s) {
  var n = s.toLowerCase().replaceAll(RegExp(r'\([^)]*\)|\[[^\]]*\]'), '');
  n = n
      .replaceAllMapped(RegExp(r'(\d)([a-z])'), (m) => '${m[1]} ${m[2]}')
      .replaceAll(RegExp(r'\b(1080p|720p|576p|480p|360p|4k|uhd|fhd|hd|sd)\b'), ' ')
      .replaceAll(RegExp(r'[^a-z0-9]'), '');
  var prev = '';
  while (prev != n) {
    prev = n;
    n = n.replaceAll(RegExp(r'(1080p|720p|576p|480p|360p|4k|uhd|fhd|hd|sd)$'), '');
  }
  return n;
}

String _ytKey(String name) => name
    .toLowerCase()
    .replaceAll(RegExp(r'[^a-z0-9]'), '')
    .replaceAll(RegExp(r'(hd|tv|television|channel)$'), '');

bool _isDeadRegular(ChannelVariant v) {
  if (v.source == 'premium' || v.source == 'indie' || v.source == 'free') {
    return false;
  }
  if (v.url != null || v.altUrls.isNotEmpty) return false;
  return !_ytLive.containsKey(_ytKey(v.name));
}

String classifyChannel(String name) {
  final n = cleanChannelName(name).toLowerCase().trim();
  if (n.contains('france 24')) return '📰 News';
  if (RegExp(r'kantipur|national gold|indigenous television').hasMatch(n)) {
    return '🇳🇵 Nepali TV';
  }
  if (n.contains('disney international')) return '🎭 Entertainment';
  if (n == 'wow' || n == 'smile' || n.contains('wwe')) {
    return '🎭 Entertainment';
  }
  bool has(List<String> ws) => ws.any(n.contains);
  if (has(['sport', 'espn', 'ten 1', 'ten 2', 'ten 3', 'ten 5', '1 sport',
    'setanta', 'dd sports', 'ptv sports', 'action sports', 'a sports',
    'npl live'])) return '🏏 Sports';
  if (has(['cbeebies', 'baby tv', 'nick', 'cartoon', 'pogo', 'disney',
    'hungama', 'discovery kids', 'lolly kids', 'sonic'])) return '🧸 Kids';
  if (has(['music', 'mtv', 'vh1', '9x', 'mastii', 'sangeet', 'b4u music',
    'sony mix', 'zoom', 'zing', 'etc bollywood', 'e 24', 'ary musik',
    'insync', 'bindass', 'm tunes', 'i love'])) return '🎵 Music';
  if (has(['discovery', 'nat geo', 'national geographic', 'animal planet',
    'tlc', 'history tv', 'bbc earth', 'cgtn doc', 'investigation',
    'kangba'])) return '🌿 Discovery';
  if (has(['bhakti', 'darshan', 'deep tv', 'dharma', 'omkar', 'satsang',
    'shadhna', 'aastha', 'sanskar', 'peace tv', 'peace of mind', 'madani',
    'daystar', 'tbn', 'angel tv', 'god tv', 'ary qtv', 'divya',
    'siddhababa'])) return '🕉 Religious';
  if (has(['hbo', 'cinemax', 'cinema', ' movies', 'movie ', 'max hd',
    'sony pix', 'pix ', 'wb', 'filmy', 'lotus', 'pictures', 'gold',
    'cineplex', 'manoranjan', 'house full', 'utv movies', 'dabangg',
    'bhojpuri cinema', 'b4u', 'sony max', 'zee bollywood', 'zee classic',
    'zee action', 'and pictures', 'cinemaworld', 'star utsav movies',
    'star gold'])) return '🎬 Movies';
  if (has(['news', 'samachar', 'tv today', 'abc news', 'cnn', 'bbc news',
    'ndtv', 'aajtak', 'republic', 'ary news', 'ptv world', 'trt',
    'al jazeera', 'france 24', 'dw-tv', 'rt english', 'times now', 'cgtn',
    'voa', 'earth news', 'satya tathya', 'sarokar', 'news x', 'abp',
    'zee news', 'india news', 'india tv', 'dd news', 'ntv news', 'araniko',
    'rapti darpan', 'capital tv', 'global tv', 'business plus', 'btv business',
    'zee business', 'good times', 'samaya', 'dd kishan'])) return '📰 News';
  if (has(['nhk', 'arirang', 'tv 5 monde', 'cuba', 'tve', 'kbs korea',
    'abc australia', 'xizang', 'ua tv', 'ary digital', 'ary family',
    'ary zindagi', 'hum sitaray', 'akash bangla', 'fashion tv', 'cinemachi',
    'wow ', 'smile ', 'go to luxe', 'gtv'])) return '🌍 International';
  if (has(['colors', 'zee tv', 'zee anmol', 'zee cafe', 'star plus',
    'star bharat', 'star world', 'star life', 'star jalsha', 'star utsav',
    'sony entertainment', 'sony sab', 'sony pal', 'and tv', 'rishtey',
    'anjan', 'hum masala', 'sahara', 'dangal', 'dd national', 'dd bharati',
    'ptc punjabi', 'disney international', 'comedy central', 'axn',
    'and pictures hd'])) return '🎭 Entertainment';
  if (has(['nepal', 'kantipur', 'ap1', 'himalaya', 'sagarmatha', 'avenues',
    'mountain tv', 'galaxy 4k', 'prime times', 'janata', 'makalu', 'metv',
    'yoho', 'ntv', 'image hd', 'gandaki', 'itv nepal', 'trishuli',
    'nice television', 'bagmati', 'everest tv', 'mithila', 'deuti',
    'kisan tv', 'paryawaran', 'rajya', 'kalika', 'fewa', 'kastamandap',
    'indigenous', 'education tv', 'krishi', 'newa', 'bhadgaun',
    'channel 4 nepal', 'tharu', 'sajha tv', 'team tv', 'moonlight',
    'namaste tv', 'buddha', 'bhairahawa', 'tv 1 hd', 'lumbini', 'tv birgunj',
    'janakpur', 'zee nepal', 'bhojpuri', 'suryodaya', 'aam nepali', 'gnnhd',
    'akash television', 'a1 tv', 'subhayatra', 'saptarangi', 'red tv',
    'yes tv', 'gorkha', 'indreni', 'prithivi', 'm star', 'bijaykilla',
    'janaki', 'tilotamma', 'devdaha', 'city one', 'samata', 'pokhara',
    'channel ace', 'arena', 'birat', 'appan', 'my tv', 'mukundasen',
    'national gold', 'jansanchar', 'him shikhar', 'space 4k',
    'himalaya premium', 'bm hd', 'health television', 'vidyalaya', 'bodhi',
    'mega tv', 'universal tv', 'life ok nepal', 'nepal mandal', 'nari',
    'sanghu', 'buddha awaaz', 'news 24'])) return '🇳🇵 Nepali TV';
  return '📺 Other';
}

String? _groupCategory(String g) {
  final t = g.toLowerCase();
  if (RegExp(r'news|business').hasMatch(t)) return '📰 News';
  if (RegExp(r'movie|cinema').hasMatch(t)) return '🎬 Movies';
  if (t.contains('music')) return '🎵 Music';
  if (t.contains('sport')) return '🏏 Sports';
  if (RegExp(r'kids|children').hasMatch(t)) return '🧸 Kids';
  if (RegExp(r'relig|devotion').hasMatch(t)) return '🕉 Religious';
  if (RegExp(r'documentary|infotainment|discovery').hasMatch(t)) {
    return '🌿 Discovery';
  }
  if (RegExp(r'entertainment|lifestyle').hasMatch(t)) {
    return '🎭 Entertainment';
  }
  return null;
}

class _Raw {
  final String id, name, logo, group, url;
  final bool needsHeaders;
  _Raw(this.id, this.name, this.logo, this.group, this.url, this.needsHeaders);
}

List<_Raw> _parsePlaylist(String text, String prefix) {
  final lines = text.split(RegExp(r'\r?\n'));
  final out = <_Raw>[];
  for (var i = 0; i < lines.length; i++) {
    final line = lines[i].trim();
    if (!line.startsWith('#EXTINF:')) continue;
    final logo = RegExp(r'tvg-logo="([^"]*)"').firstMatch(line)?[1] ?? '';
    final group = RegExp(r'group-title="([^"]*)"').firstMatch(line)?[1] ?? '';
    final name = line.substring(line.lastIndexOf(',') + 1).trim();
    String? url;
    var needsHeaders = false;
    for (var j = i + 1; j < lines.length; j++) {
      final next = lines[j].trim();
      if (next.isEmpty) continue;
      if (next.startsWith('#EXTINF:')) break;
      if (next.startsWith('#')) {
        if (RegExp(r'^#EXTVLCOPT:.*(http-referrer|http-user-agent)',
                    caseSensitive: false)
                .hasMatch(next) ||
            next.toUpperCase().startsWith('#EXTHTTP')) {
          needsHeaders = true;
        }
        continue;
      }
      url = next;
      break;
    }
    if (name.isNotEmpty && url != null) {
      out.add(_Raw('$prefix-${out.length}', name, logo, group, url,
          needsHeaders));
    }
  }
  return out;
}

bool _usableExtra(_Raw ch) {
  final u = ch.url;
  if (!u.startsWith('https://')) return false;
  if (RegExp(r'^https://(\d+\.\d+\.\d+\.\d+|\[)').hasMatch(u)) return false;
  if (ch.needsHeaders) return false;
  if (RegExp(r'\.(mpd|ts)(\?|$)', caseSensitive: false).hasMatch(u)) {
    return false;
  }
  if (RegExp(r'geo[- ]?blocked', caseSensitive: false).hasMatch(ch.name)) {
    return false;
  }
  return true;
}

class ChannelsApi {
  static const _worker = 'https://aayush-tv-minter.aayushjoshi592.workers.dev';

  static Future<List<ChannelGroup>> list() async {
    Future<T?> guard<T>(Future<T> f) async {
      try {
        return await f;
      } catch (_) {
        return null;
      }
    }

    final results = await Future.wait([
      guard(Api.getJson('${Api.site}/channels-cache.json?v=3',
          timeout: const Duration(seconds: 15))),
      guard(Api.getText('https://iptv-org.github.io/iptv/countries/np.m3u',
          timeout: const Duration(seconds: 15))),
      guard(Api.getText(
          'https://iptv-nexus-xtream.bulutworks.workers.dev/m3u?country=in,np&online=1',
          timeout: const Duration(seconds: 20))),
      guard(Api.getText(
          'https://raw.githubusercontent.com/BuddyChewChew/app-m3u-generator/main/playlists/samsungtvplus_in.m3u',
          timeout: const Duration(seconds: 20))),
      guard(rootBundle.loadString('assets/premium_channels.json')),
    ]);
    final tech = results[0] as Map?;
    final indieText = results[1] as String?;
    final extraTexts = [results[2] as String?, results[3] as String?];
    final premiumJson = results[4] as String?;

    final merged = <ChannelVariant>[];
    final byNorm = <String, ChannelVariant>{};
    final presetCat = <String, String>{}; // variant id -> category

    if (tech != null) {
      for (final e in (tech['channels'] as List? ?? [])) {
        final m = e as Map;
        final v = ChannelVariant('${m['id']}', '${m['name']}',
            '${m['logo'] ?? ''}', 'regular');
        merged.add(v);
        byNorm.putIfAbsent(_norm(v.name), () => v);
      }
    }
    void attachOrAdd(_Raw ch, {required bool extra}) {
      if (_deadUrls.any(ch.url.contains)) return;
      final k = _norm(ch.name) == 'kantipurtv' ? 'kantipur' : _norm(ch.name);
      final hit = byNorm[k];
      if (hit != null) {
        if (!hit.altUrls.contains(ch.url) &&
            (!extra || hit.altUrls.length < 4)) {
          hit.altUrls.add(ch.url);
        }
      } else {
        final v = ChannelVariant(ch.id, ch.name, ch.logo, 'indie',
            url: ch.url);
        merged.add(v);
        byNorm.putIfAbsent(_norm(ch.name), () => v);
        if (extra) {
          final byName = classifyChannel(ch.name);
          final cat = byName == '🇳🇵 Nepali TV'
              ? byName
              : _groupCategory(ch.group);
          if (cat != null) presetCat[v.id] = cat;
        }
      }
    }

    if (indieText != null) {
      for (final ch in _parsePlaylist(indieText, 'indie')) {
        attachOrAdd(ch, extra: false);
      }
    }
    const prefixes = ['ch2', 'ch3'];
    for (var i = 0; i < extraTexts.length; i++) {
      final text = extraTexts[i];
      if (text == null) continue;
      for (final ch in _parsePlaylist(text, prefixes[i]).where(_usableExtra)) {
        attachOrAdd(
            _Raw(ch.id, ch.name,
                ch.logo.startsWith('https://') ? ch.logo : '', ch.group,
                ch.url, ch.needsHeaders),
            extra: true);
      }
    }
    if (premiumJson != null) {
      for (final e in jsonDecode(premiumJson) as List) {
        final m = e as Map;
        final v = ChannelVariant('${m['id']}', '${m['name']}',
            '${m['logo'] ?? ''}', 'premium',
            key: '${m['key']}');
        merged.add(v);
        presetCat[v.id] = premiumCat;
        byNorm.putIfAbsent(_norm(v.name), () => v);
      }
    }
    final free = ChannelVariant(
        'free-speed-sport-1',
        'Speed Sport 1',
        'https://thumb.wikimedia.org/wikipedia/commons/thumb/d/d1/Speed_Channel.svg/500px-Speed_Channel.svg.png',
        'free',
        url:
            'https://linear-599.frequency.stream/dist/stirr/599/hls/master/playlist.m3u8');
    if (!byNorm.containsKey(_norm(free.name))) merged.add(free);

    // Clean names, classify, drop test entries, exact dedupe.
    final seenIds = <String>{}, seenUrls = <String>{}, seenNames = <String>{};
    final entries = <(ChannelVariant, String)>[];
    for (final v in merged) {
      final name = cleanChannelName(v.name);
      if (RegExp(r'^test\d*$', caseSensitive: false).hasMatch(name.trim())) {
        continue;
      }
      final cat = presetCat[v.id] ?? classifyChannel(name);
      final nameKey =
          '$cat|${name.toLowerCase().replaceAll(RegExp(r'[^a-z0-9+]'), '')}';
      if (seenIds.contains(v.id)) continue;
      if (v.url != null && seenUrls.contains(v.url)) continue;
      if (seenNames.contains(nameKey)) continue;
      seenIds.add(v.id);
      if (v.url != null) seenUrls.add(v.url!);
      seenNames.add(nameKey);
      entries.add((
        ChannelVariant(v.id, name, v.logo, v.source,
            url: v.url, altUrls: v.altUrls, key: v.key),
        cat
      ));
    }

    // Group same-name variants into one card (Server options).
    final groups = <String, List<(ChannelVariant, String)>>{};
    for (final e in entries) {
      final k = _norm(e.$1.name);
      groups.putIfAbsent(k.isEmpty ? e.$1.id : k, () => []).add(e);
    }
    int score(ChannelVariant v) =>
        (RegExp(r'\bHD\b', caseSensitive: false).hasMatch(v.name) ? 0 : 2) +
        (v.source == 'premium' ? 1 : 0);
    final out = <ChannelGroup>[];
    for (final variants in groups.values) {
      // Dart sort is unstable; keep site order within equal scores.
      final indexed = variants.asMap().entries.toList()
        ..sort((a, b) {
          final d = score(a.value.$1) - score(b.value.$1);
          return d != 0 ? d : a.key - b.key;
        });
      variants
        ..clear()
        ..addAll(indexed.map((e) => e.value));
      final main = variants.first;
      final cats = <String>{};
      for (final v in variants) {
        cats.add(v.$2);
        if (v.$1.source == 'premium') cats.add(classifyChannel(v.$1.name));
      }
      final g = ChannelGroup(
          main.$1.name,
          main.$1.name.trim().toLowerCase() == 'npl live'
              ? ''
              : main.$1.logo,
          main.$2,
          cats,
          variants.map((v) => v.$1).toList());
      // Online tier: dead group = offline; official-live-only =
      // checking until probed.
      if (g.variants.every(_isDeadRegular)) {
        g.tier = 2;
      } else {
        var key = '';
        var only = true;
        for (final v in g.variants) {
          if (_isDeadRegular(v)) continue;
          final k = _ytKey(v.name);
          if (v.source == 'premium' ||
              v.source == 'indie' ||
              v.source == 'free' ||
              v.url != null ||
              v.altUrls.isNotEmpty ||
              !_ytLive.containsKey(k)) {
            only = false;
            break;
          }
          key = k;
        }
        if (only && key.isNotEmpty) {
          g.ytKey = key;
          g.tier = 1;
        }
      }
      out.add(g);
    }
    const prio = [
      '🇳🇵 Nepali TV', '🏏 Sports', '⭐ Premium', '📰 News',
      '🎭 Entertainment', '🎬 Movies', '🧸 Kids', '🎵 Music',
      '🌿 Discovery', '🕉 Religious', '🌍 International', '📺 Other',
    ];
    out.sort((a, b) {
      final p = prio.indexOf(a.category) - prio.indexOf(b.category);
      if (p != 0) return p;
      return displayChannelName(a.name)
          .toLowerCase()
          .compareTo(displayChannelName(b.name).toLowerCase());
    });
    return out;
  }

  /// Probe official-live-only tiles; sets tier 0 (live) or 2.
  static Future<void> probeYt(ChannelGroup g) async {
    if (g.ytKey.isEmpty) return;
    try {
      final handle = _ytLive[g.ytKey]!;
      final d = await Api.getJson(
          '$_worker/api/stream?ytlive=${Api.q(handle)}&cb=${DateTime.now().millisecondsSinceEpoch}',
          timeout: const Duration(seconds: 12));
      if (d['live'] != true || d['videoId'] == null) {
        g.tier = 2;
        return;
      }
      final o = await Api.getJson(
          'https://www.youtube.com/oembed?url=${Api.q('https://www.youtube.com/watch?v=${d['videoId']}')}&format=json',
          timeout: const Duration(seconds: 12));
      final author = '${o['author_url'] ?? ''}'.toLowerCase();
      if (!author.endsWith('/@${handle.toLowerCase()}')) {
        g.tier = 2;
        return;
      }
      g.ytVideoId = '${d['videoId']}';
      g.tier = 0;
    } catch (_) {
      g.tier = 2;
    }
  }

  static Future<String?> _chResolve(String u) async {
    try {
      final d = await Api.getJson(
          '$_worker/api/stream?chresolve=${Api.q(u)}',
          timeout: const Duration(seconds: 8));
      final url = d['url']?.toString();
      if (url != null && url.startsWith('https://')) return url;
    } catch (_) {}
    return null;
  }

  /// Resolve every native-playable server for a group, in order.
  /// Embed-only premium sources are skipped (no WebView in app).
  static Future<List<PlaySource>> play(ChannelGroup g) async {
    final out = <PlaySource>[];
    final seen = <String>{};
    void add(String url) {
      if (seen.add(url)) {
        out.add(PlaySource(url, headers: {'User-Agent': Api.browserUa}));
      }
    }

    for (final v in g.variants) {
      if (_isDeadRegular(v)) continue;
      if (v.source == 'premium' && v.key != null) {
        try {
          final d = await Api.getJson(
              '${Api.minter}/api/resolve?ch=${Api.q(v.key!)}&cb=${DateTime.now().millisecondsSinceEpoch}',
              timeout: const Duration(seconds: 15));
          final sources = (d['sources'] as List?) ??
              (d['url'] != null
                  ? [
                      {'kind': 'hls', 'url': d['url']}
                    ]
                  : []);
          for (final s in sources) {
            final m = s as Map;
            final kind = '${m['kind']}';
            if ((kind == 'hls' || kind == 'dash' || kind == 'direct') &&
                m['url'] != null) {
              add('${m['url']}');
            }
          }
        } catch (_) {}
      } else if (v.url != null) {
        var u = v.url!;
        if (!u.toLowerCase().contains('.m3u8')) {
          u = await _chResolve(u) ?? u;
        }
        add(u);
      }
      for (final alt in v.altUrls) {
        var u = alt;
        if (!u.toLowerCase().contains('.m3u8')) {
          u = await _chResolve(u) ?? u;
        }
        add(u);
      }
      if (out.length >= 6) break;
    }
    return out.take(6).toList();
  }
}
