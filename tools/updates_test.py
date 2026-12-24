"""Check simulated release states and native controls without using the network."""
from pathlib import Path
from PIL import ImageChops
import os

exec(Path('tools/ui_test.py').read_text(encoding='utf8').split("assert not window('PulseBridge')")[0])
assert not window('PulseBridge'), 'Exit PulseBridge first'
Path('target').mkdir(exist_ok=True)
prefs = Path(os.environ['LOCALAPPDATA']) / 'PulseBridge' / 'updates.txt'
def settings():
    return prefs.read_bytes() if prefs.exists() else None
original = settings()
states = []
for state in ['current', 'failed', 'available']:
    exe = Path('dist/PulseBridge.exe').resolve()
    flags = [] if state=='current' else ['--update-'+state]
    app = subprocess.Popen([str(exe),'--ui-test','--reduce-motion',*flags])
    try:
        deadline=time.monotonic()+5
        while time.monotonic()<deadline:
            main=window('PulseBridge')
            if main and u.IsWindowVisible(main):break
            time.sleep(.01)
        assert main and u.IsWindowVisible(main)
        scale=u.GetDpiForWindow(main)/96
        def shot(name):
            time.sleep(.2)
            return save(main,'target/updates-'+name+'.png')
        def dot(im):
            return im.getpixel((round(171*scale),round(344*scale)))==(229,68,82)
        def timer():
            u.SendMessageW(main,0x113,3,0)
        def status(im):
            return im.crop(tuple(round(n*scale) for n in [298,122,688,146]))
        time.sleep(.18)
        click(main,80,350)
        idle=shot('initial')
        timer()
        image=shot(state)
        assert ImageChops.difference(status(idle),status(image)).getbbox()
        assert dot(image)==(state=='available')
        states.append(status(image).tobytes())
        if state=='available':
            click(main,628,408)
            assert not dot(shot('later'))
            timer()
            assert not dot(shot('snoozed'))
            click(main,752,119)
            assert dot(shot('manual'))
            click(main,279,406)
            assert not dot(shot('skip'))
            timer()
            assert not dot(shot('skipped'))
            click(main,790,211)
            off=shot('off')
            timer()
            assert status(shot('disabled')).tobytes()==status(off).tobytes()
            click(main,752,119)
            assert dot(shot('manual-off'))
            u.SendMessageW(main,0x10,0,0)
            assert not u.IsWindowVisible(main)
            u.SendMessageW(main,0x8002,1,1029) # simulated tray notification click
            assert u.IsWindowVisible(main) and dot(shot('tray'))
        u.SendMessageW(main,0x111,7,0)
        assert app.wait(timeout=5)==0
    finally:
        if app.poll() is None:app.terminate()
assert len(set(states))==3 and original==settings()
print('PASS: current, offline, available, snooze, skip, manual override, disable, tray click, isolated preferences')
