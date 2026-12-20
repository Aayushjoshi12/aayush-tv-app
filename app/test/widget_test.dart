import 'package:flutter_test/flutter_test.dart';
import 'package:aayush_tv/api.dart';

void main() {
  test('Title.fromMeta parses catalog meta', () {
    final t = Title.fromMeta({
      'imdb_id': 'tt0468569',
      'name': 'The Dark Knight',
      'type': 'movie',
      'year': '2008',
      'imdbRating': '9.0',
      'genres': ['Action'],
    });
    expect(t.name, 'The Dark Knight');
    expect(t.year, '2008');
    expect(t.imdbId, 'tt0468569');
  });

  test('native sports sources filter embed kinds', () {
    final sources = SportsApi.nativeSources({
      'sources': [
        {'kind': 'iframe', 'ref': 'x'},
        {'kind': 'cdnlivetv', 'ref': 'y'},
        {'kind': 'ppv', 'ref': 'z'},
      ]
    });
    expect(sources.length, 1);
    expect(sources.first['kind'], 'cdnlivetv');
  });
}
