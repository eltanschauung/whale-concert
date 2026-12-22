import array, cmath, math, sys
from pathlib import Path

for stream, rate in [('game', 24000), ('mic', 48000), ('hear', 48000)]:
    samples = array.array('h', (Path(sys.argv[1])/stream).read_bytes())[-rate//2:]
    def amplitude(freq):
        # Short windows tolerate PipeWire resampling and phase jumps.
        n = rate // 10
        return sorted(2 * abs(sum(v * cmath.exp(1j * math.tau * freq * i / rate)
                                  for i, v in enumerate(samples[j:j+n]))) / n
                      for j in range(0, 5*n, n))[2]
    music, mic = amplitude(997), amplitude(433)
    print(stream, sys.argv[2], music, mic)
    if stream != "hear" and sys.argv[2]=="voice":
        assert music < 30
    else:
        assert music > 100
    if stream != 'hear' and sys.argv[2] in ('on','voice'):
        assert mic > 100
    else:
        assert mic < 30
