"""Exercise native per-app menus and the Windows image picker with synthetic data."""
from pathlib import Path
from PIL import Image,ImageDraw,ImageChops
exec(Path('tools/ui_test.py').read_text(encoding='utf8').split("assert not window('PulseBridge')")[0])
assert not window('PulseBridge')
Path('target').mkdir(exist_ok=True)
icon=Path('target/test-icon.png').resolve()
img=Image.new('RGB',(100,80),'#db2477');ImageDraw.Draw(img).ellipse((28,18,72,62),fill='#ffd282');img.save(icon)
app=subprocess.Popen([str(Path('dist/PulseBridge.exe').resolve()),'--ui-test','--reduce-motion'])
main=None
def owned(class_name,name=None):
    deadline=time.monotonic()+4
    while time.monotonic()<deadline:
        pid=w.DWORD();hwnd=w.HWND(u.FindWindowW(class_name,name))
        if hwnd and u.GetWindowThreadProcessId(hwnd,c.byref(pid)) and pid.value==app.pid and u.IsWindowVisible(hwnd):return hwnd
        time.sleep(.02)
    raise AssertionError((class_name,name))
def choose(x,index,count):
    click(main,x,156)
    menu=owned('#32768');time.sleep(.13)
    handle=w.HMENU(u.SendMessageW(menu,0x1e1,0,0));assert u.GetMenuItemCount(handle)==count
    u.SendMessageW(menu,0x1e5,index,0)
    print('Menu item states:',[u.GetMenuState(handle,i,0x400) for i in range(count)])
    u.PostMessageW(menu,0x100,13,1)
    time.sleep(.38)
    if u.IsWindowVisible(menu):
        u.PostMessageW(main,0x1f,0,0);raise AssertionError('menu navigation')
def example(name):
    u.SendMessageW(main,0x111,13,0);time.sleep(.1)
    assert u.IsWindowVisible(popup)
    result=save(popup,'target/'+name+'.png');u.SendMessageW(popup,0x100,27,0);wait_hidden()
    return result
try:
    main=owned('PulseBridge.Window.1','PulseBridge');popup=window('PulseBridge Preview')
    width=require_default_dashboard(main)
    time.sleep(.23);click(main,36,202);time.sleep(.1);click(main,width-106,434);time.sleep(.13)
    full=example('rules-normal')
    choose(width-187,1,3);save(main,'target/apps-mode.png');title=example('rules-title');assert title.height<full.height
    choose(width-187,2,3);hidden=example('rules-hidden');assert title.tobytes()!=hidden.tobytes()
    choose(width-187,0,3);assert example('rules-restored').tobytes()==full.tobytes()
    print('PASS: three content modes and restore')
    click(main,width-280,156);dlg=owned('#32770','选择通知图标');time.sleep(.4)
    u.GetDlgItem.restype=w.HWND
    edits=[]
    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    def child(h,lp):
        data=c.create_unicode_buffer(80);u.GetClassNameW(h,data,len(data))
        if data.value=='Edit' and u.IsWindowVisible(h):edits.append(w.HWND(h))
        return 1
    u.EnumChildWindows(dlg,child,0)
    print('file name controls', [u.GetDlgCtrlID(e) for e in edits]);assert len(edits)==1
    assert u.SendMessageW(edits[0],12,0,c.c_wchar_p(str(icon)))
    time.sleep(.15)
    u.PostMessageW(w.HWND(u.GetDlgItem(dlg,1)),0xf5,0,0);time.sleep(.95)
    assert not u.IsWindowVisible(dlg),'file chooser still visible'
    custom=example('rules-custom');diff=ImageChops.difference(custom,full).getbbox();print('Custom icon changed region:',diff)
    assert diff and diff[2]<=48 and diff[3]<=48
    assert custom.getpixel((32,27))[0]>220
    save(main,'target/apps-custom.png')
    choose(width-280,1,2);assert example('rules-reset').tobytes()==full.tobytes()
    print('PASS: PNG import from native picker, popup icon and reset')
finally:
    if main and u.IsWindowEnabled(main):u.PostMessageW(main,0x111,7,0)
    try:app.wait(timeout=1)
    except subprocess.TimeoutExpired:app.terminate();app.wait(timeout=4)
