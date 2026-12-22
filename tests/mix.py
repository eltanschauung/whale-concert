import array, cmath, math, sys
from pathlib import Path

for stream, rate in [('game', 24000), ('mic', 48000), ('hear', 48000)]:
    samples = array.array('h', (Path(sys.argv[1])/stream).read_bytes())[-rate//2:]
    def amplitude(freq):
        return 2 * abs(sum(v * cmath.exp(1j * math.tau * freq * i / rate)
                           for i, v in enumerate(samples))) / len(samples)
    music, mic = amplitude(997), amplitude(433)
    print(stream, sys.argv[2], music, mic)
    assert music > 100
    if stream != 'hear' and sys.argv[2] == 'on':
        assert mic > 100
    else:
        assert mic < 30
