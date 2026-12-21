"""Emit English speech fixtures as UTF-8 JSONL. Offline unless --gradium is set."""

import argparse
import hashlib
import json
import sys
from urllib.request import urlopen


# Cross each set of tokens with five contexts, varying position and prosody.
# A slash surrounded by spaces separates alternatives, not literal URL slashes.
CASES = {
    'numbers': (
        '1,001 / 80,080 / 2,000,002 / 999,999 / 12,345,678',
        'We counted {} entries twice. / Are all {} seats taken? / Of the {} votes cast, six were blank. / The final tally: {}. / Exactly {} people tuned in live.'),
    'decimals': (
        '0.0007 / -1.05 / +3.140 / 6.02e23 / 10⁻⁶',
        'Write {} in scientific notation. / Why did the meter read {}? / A value of {} would break the scale. / Is {} within tolerance or not? / I rounded {} to two places.'),
    'money': (
        '$0.09 / £1,001.40 / €89.99 / ¥50,000 / US$3.5 million',
        'We still owe {} in fees. / The refund came to {}! / For {}, would you risk it? / Nobody noticed the missing {} until Friday. / Please deduct {} from the total.'),
    'percent': (
        '0.01% / 12½% / 99.95% / 3.7% / ⅔%',
        'Only {} of the samples passed. / The tax rose by {} overnight. / Does {} sound right to you? / We aimed for {} but missed. / At {}, the margin was razor thin.'),
    'measurements': (
        '2½ kg / 1.01 g / ⅛ oz / 3.5 lbs / 750 mg',
        'Set aside {} of salt. / Without the lid it weighs {}. / Could you spare {} of copper? / The label says {} net. / We lost another {} in transit.'),
    'temperature': (
        '-40°F / 0°C / +17.5°C / 273.15 K / 98.6°F',
        'The probe registered {} at dawn. / At {}, the coating cracked. / Can the chamber hold {} for an hour? / Warm the sample slowly to {}. / Our baseline was {}, give or take a degree.'),
    'dates': (
        'Feb. 29, 2024 / 2000-01-01 / 31 Dec 1999 / the 4th of July / 03/14/2025',
        'The first receipt is dated {}. / By {}, the river had frozen over. / Who was on duty on {}? / Going back to {}, I remember the noise. / They circled {} in red ink.'),
    'times': (
        '00:01 UTC / 9:05 a.m. / 12:00 noon / 23:59:59 / 7 p.m. EDT',
        'Meet me at {} sharp. / By {}, both crews had left. / Is {} too late to call? / The {} train skips our stop. / I set my watch to {} and waited.'),
    'names': (
        'Siobhán O’Neill / Dr. Nguyễn / José de la Cruz / Ms. Chloë Li / Jean-Luc Dufour III',
        '{} won by a hair. / Did you tell {} about the delay? / Our next guest, {}, studies whales. / Please welcome {} to the stage! / The envelope was addressed to {} alone.'),
    'places': (
        'Worcester, Mass. / Łódź / Reykjavík / São Paulo / St. Louis, MO',
        'Our flight to {} was canceled. / From {} we headed west. / Have you ever been to {}? / The last postcard came from {} in May. / On arrival in {}, check the local time.'),
    'code': (
        'x != 0 / foo_bar(42) / a[i++] / count >= 10 / obj?.name',
        'What does `{}` return? / Evaluate {} before continuing. / The expression `{}` appears twice. / I pasted {} into the debugger. / Try replacing `{}` with a constant.'),
    'paths': (
        r'~/src/main.rs / C:\Users\Jo\notes.txt / ./a-b_v2.csv / /var/log/app.1 / ../Q4 report.pdf',
        'Read {} line by line. / Did you back up {} yesterday? / Open “{}” in a new tab. / The full path is {}. / A copy of {} should be enough.'),
    'urls': (
        'https://example.org/a?b=1&c=2 / www.example.com / https://docs.example.net/v2/#faq / http://localhost:8080 / https://example.com/a%20b',
        'Visit {} for details. / Is {} still live? / We linked to {} twice. / The address, {}, changed last week. / Paste {} into the field below.'),
    'email': (
        'a.b+tag@example.org / no-reply@example.net / Q4@example.com / team_2@lab.example.org / jo@example.com',
        'Send a copy to {} today. / Is {} on the list? / The reply came from {}. / Add {} as a contact. / I spelled out {} over the phone.'),
    'identifiers': (
        'B-52 / RX007A / 00:1F:2A / A1B 2C3 / X-0-O-1-I',
        'Please read back code {}. / Did you mean {} or something else? / The tag marked {} went missing. / Look for {} near the hinge. / Enter {} without spaces.'),
    'acronyms': (
        'NASA / the BBC / UNESCO / the FBI / MIT',
        '{} issued a statement. / Has {} replied yet? / The letter from {} arrived at HQ. / We spoke to {} via video link. / A former intern at {} took notes.'),
    'punctuation': (
        'wait… what?! / yes (and no) / stop, look, listen / a “small” mistake / ready; set; go!',
        'She whispered “{}” softly. / Did he really say “{}”? / The actor read “{}” aloud. / I wrote “{}” in the margin. / His last words (“{}”) startled me.'),
    'repetition': (
        'no, no, no / tick tock, tick tock / go go go / again and again and again / one, two, two, one',
        'They chanted “{}” in unison. / I heard “{}” through the wall. / Repeat after me: {}. / Why does the chorus go “{}”? / The echo went “{}” and faded.'),
    'homographs': (
        'record the record / wind the clock in the wind / lead the search for lead / read what I read yesterday / bow beside the bow of the ship',
        'Will you {}? / We agreed to {} at dawn. / I tried to {} without laughing. / Please {} once more. / Nobody expected her to {} so quickly.'),
    'clusters': (
        'sixth street signs / crisp crusts / rural railway maps / thin tin tins / fresh French fries',
        'She sells {} by the dozen. / Say “{}” six times fast. / Who sketched those {}? / We saw {} through the glass. / Three thieves stole the {} last night.'),
}

PASSAGES = {
    'news': '''PORT LARK, Monday. The first ferry in eleven weeks tied up at Pier 3 at 6:05 a.m., carrying a school bus, two milk trucks and a single paying passenger. A crowd of about 140 watched from the seawall.

Officials had promised a full timetable by Friday. But a second inspection found cracks in the ramp on the island side, and for now the captain can unload only at high tide.

“That's two trips on a good day,” said dockmaster Una Bell. The county will keep its temporary bus route running until both ramps reopen.''',
    'technical': '''A recorder writes 48,000 samples per second into a ring buffer. The display reads them in blocks of 512. If the display falls behind, the recorder must not wait for the screen to catch up.

Give each block a sequence number. Before drawing a waveform, compare that number with the last one you saw. A gap means the producer has wrapped around and overwritten unread data.

To test this, pause the display for 2.5 seconds. On resuming, expect a blank strip followed by fresh audio, not a straight line joining two unrelated peaks.''',
    'article': '''Why do people walk the long way across Market Square? On a map the diagonal path looks irresistible. In person it offers almost nowhere to stop, and the glare off the paving stones makes it hard to see a familiar face.

I spent three afternoons tracing routes on a paper plan. By four o’clock a thick blue line ran along the shaded edge of the flower stalls. Even people carrying heavy parcels took that detour.

The merchants had a simpler explanation than mine. The baker puts out a tray of broken biscuits at half past three.''',
    'finance': '''At the close of Q2, Lantern Works reported sales of $1.2 million, up 8% from a year earlier. Operating profit slipped from $92,000 to $81,500 as the cost of imported glass rose.

Cash tells a different story. Three wholesale customers paid early, bringing forward nearly $60,000 that management had expected in August. That benefit will not recur next quarter.

The board left its dividend unchanged at $0.04 per share. It deferred a vote on the new kiln until the September meeting.''',
    'book': '''On the night the lake gave back the piano, Nell was mending a hole in her father's coat. She heard a single soft note, then the scrape of wood on stone. The needle disappeared into the lining.

Down by the jetty a row of pale keys caught the moonlight. A little water ran out whenever a wave lifted the far end. Nell put a finger on middle C and felt something knock back.

She went indoors for a lantern. By the time she returned, every dog in the village was sitting on the shore.''',
    'dialogue': '''“You said the blue one,” Max said. “There were three blue ones, so I brought them all.”

“All three boats? How did you get them past the lock?”

“I didn't. They're still on the other side. Have you got the key?”

Ruth looked at the narrow brass key in her palm. “When I said the blue one, Max, I meant the envelope.”

“Oh,” he said after a while. “In that case, it's in my pocket.”''',
}


def offline(stress=False):
    for category, (tokens, frames) in CASES.items():
        for i, frame in enumerate(frames.split(' / ')):
            for j, token in enumerate(tokens.split(' / ')):
                yield dict(id=f'local-{category}-{i}-{j}', category=category,
                           text=frame.format(token))
    for category, text in PASSAGES.items():
        yield dict(id='local-' + category, category=category, text=text)
    if stress:
        # Roughly an hour at 150 words/minute. Keep whole passages and a unique tail.
        cycle = '\n\n'.join(PASSAGES.values())
        sections = [f'Section {i + 1}.\n\n{cycle}' for i in range(9000 // len(cycle.split()))]
        sections.append('The final recording ends here, beside the old copper lighthouse.')
        yield dict(id='local-hour', category='stress', text='\n\n'.join(sections))


REVISION = '2911a3d7e55a5b069ff279091ec9691e22aec9da'
SHA256 = '5219249cd5ae947680bfbb2a2d504249e81badf94cf28ada5551bec7867b10ee'
CREDIT = ('Gradium TTS hard sentences (202610) by Gradium, CC BY 4.0 '
          'https://creativecommons.org/licenses/by/4.0/ | Open TTS Leaderboard copy: '
          'https://huggingface.co/datasets/hf-audio/gradium-hard-sentences-202610/tree/'
          + REVISION + ' | English only, entity annotations omitted.')


def gradium():
    # The Hub stores only Parquet. Its JSON viewer serves a moving snapshot,
    # so verify every revision header and the complete projected data before use.
    rows = []
    for offset in range(0, 500, 100):
        url = ('https://datasets-server.huggingface.co/rows?dataset=hf-audio%2F'
               f'gradium-hard-sentences-202610&config=tts&split=en&offset={offset}&length=100')
        with urlopen(url, timeout=30) as response:
            if response.headers.get('x-revision') != REVISION:
                raise ValueError('unexpected Gradium revision')
            page = json.load(response)
        if page['num_rows_total'] != 500 or len(page['rows']) != 100:
            raise ValueError('unexpected Gradium row count')
        rows.extend({key: item['row'][key] for key in ('id', 'category', 'text')}
                    for item in page['rows'])
    if hashlib.sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest() != SHA256:
        raise ValueError('Gradium checksum mismatch')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__, epilog=CREDIT)
    parser.add_argument('--stress', action='store_true', help='append an hour-scale fixture')
    parser.add_argument('--gradium', action='store_true', help='download and append 500 English cases')
    args = parser.parse_args()
    rows = list(offline(args.stress))
    if args.gradium:
        print(CREDIT, file=sys.stderr)
        try:
            rows.extend(gradium())
        except (OSError, ValueError, KeyError, TypeError) as exc:
            parser.error(f'Gradium download failed: {exc}')
    for row in rows:
        print(json.dumps(row))


if __name__ == '__main__':
    main()
