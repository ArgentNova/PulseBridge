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
        width=require_default_dashboard(main)
        def shot(name):
            time.sleep(.2)
            return save(main,'target/updates-'+name+'.png')
        def dot(im):
            return im.getpixel((round(47*scale),round(458*scale)))==(229,68,82)
        def timer():
            u.SendMessageW(main,0x113,3,0)
        def status(im):
            return im.crop(tuple(round(n*scale) for n in [182,170,688,194]))
        time.sleep(.18)
        click(main,36,468)
        idle=shot('initial')
        timer()
        image=shot(state)
        assert ImageChops.difference(status(idle),status(image)).getbbox()
        assert dot(image)==(state=='available')
        states.append(status(image).tobytes())
        if state=='available':
            click(main,width-224,456)
            assert not dot(shot('later'))
            timer()
            assert not dot(shot('snoozed'))
            click(main,width-102,168)
            assert dot(shot('manual'))
            click(main,162,456)
            assert not dot(shot('skip'))
            timer()
            assert not dot(shot('skipped'))
            click(main,width-90,258)
            off=shot('off')
            timer()
            assert status(shot('disabled')).tobytes()==status(off).tobytes()
            click(main,width-102,168)
            assert dot(shot('manual-off'))
            u.SendMessageW(main,0x10,0,0)
            assert not u.IsWindowVisible(main)
            u.SendMessageW(main,0x8002,1,1029) # simulated tray notification click
            assert u.IsWindowVisible(main) and dot(shot('tray'))
            # The main window is borderless, so MoveWindow sets the client size.
            assert u.MoveWindow(main,0,0,round(680*scale),round(432*scale),True)
            def short_dot(im):
                # The About entry is y = height - 56 - 4*34 at this height.
                return im.getpixel((round(47*scale),round(250*scale)))==(229,68,82)
            assert short_dot(shot('short-available'))
            # Enabling automatic checks immediately applies the earlier wide-window skip.
            click(main,614,211)
            suppressed=shot('short-auto-suppressed')
            assert not short_dot(suppressed)
            click(main,578,153)
            assert short_dot(shot('short-restored'))
            click(main,476,371) # Later: visible in the short release card.
            later=shot('short-later')
            assert not short_dot(later)
            click(main,578,153) # Manual check restores the simulated release.
            assert short_dot(shot('short-manual'))
            # A mouse click clears focus. Tab through pairing, navigation,
            # the rail toggle, manual check and automatic check to Skip.
            for _ in range(12):
                u.SendMessageW(main,0x100,9,0)
            u.SendMessageW(main,0x100,13,0)
            skipped=shot('short-keyboard-skip')
            assert not short_dot(skipped)
            status_box=tuple(round(n*scale) for n in [182,154,510,178])
            assert ImageChops.difference(later.crop(status_box),skipped.crop(status_box)).getbbox()
            assert skipped.crop(status_box).tobytes()==suppressed.crop(status_box).tobytes()
            timer()
            assert not short_dot(shot('short-keyboard-skipped'))
        u.SendMessageW(main,0x111,7,0)
        assert app.wait(timeout=5)==0
    finally:
        if app.poll() is None:app.terminate()
assert len(set(states))==3 and original==settings()
print('PASS: current, offline, available, snooze, skip, manual override, disable, tray click, isolated preferences')
