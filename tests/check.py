import sys, json, array, math, subprocess
from pathlib import Path
t=Path(sys.argv[1])
active=sys.argv[2]=="active"
def pa(*args):
    return subprocess.check_output(["pactl",*args],text=True).strip()
def devices(kind):
    return {int(i['index']):i['name'] for i in json.loads(pa('-f','json','list',kind))}
sources=devices('sources')
sinks=devices('sinks')
print(sys.argv[2],sources,sinks)
assert pa('get-default-sink')=='test_output'
assert pa('get-default-source')=='test_mic'
def stream(file,bin,dev,field):
    rows=json.loads((t/file).read_text())
    print([(r['properties'].get('application.process.binary'),r[field]) for r in rows])
    return [dev[r[field]] for r in rows if r['properties'].get('application.process.binary')==bin]
assert stream('players','vlc',sinks,'sink')==['whale_concert_bus' if active else 'test_output']
assert stream('recorders','tf_linux64',sources,'source')==['whale_concert_mic' if active else 'test_mic']
assert stream('recorders','steam',sources,'source')==['whale_concert_mic' if active else 'test_mic']
assert any(r['properties'].get('node.dont-reconnect')=='true' for r in json.loads((t/'recorders').read_text()))
assert stream('recorders','pacat',sources,'source')==['test_mic']
if active:
    x=array.array('h',(t/'mic').read_bytes())[-24000:]
    tone=2*abs(sum(v*complex(math.cos(i*997*math.tau/48000),math.sin(i*997*math.tau/48000)) for i,v in enumerate(x)))/24000
    print('997 Hz amplitude',tone)
    assert tone>100
    game=array.array('h',(t/'game').read_bytes())[-12000:]
    assert 2*abs(sum(v*complex(math.cos(i*997*math.tau/24000),math.sin(i*997*math.tau/24000)) for i,v in enumerate(game)))/12000>100
else:
    assert 'whale_concert' not in pa('list','short','modules')
