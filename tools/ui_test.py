"""Smoke test the packaged Win32 windows using synthetic data only."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import subprocess
import time
from PIL import Image

u, g = c.windll.user32, c.windll.gdi32
u.SetProcessDPIAware()
u.FindWindowW.restype=w.HWND
u.GetForegroundWindow.restype=w.HWND
u.GetDC.restype=w.HDC
g.CreateCompatibleDC.restype=w.HDC
g.CreateCompatibleBitmap.restype=w.HBITMAP
g.SelectObject.restype=w.HANDLE
def window(title):
    return w.HWND(u.FindWindowW('PulseBridge.Window.1',title))
def save(hwnd,filename):
    rect=w.RECT()
    assert u.GetClientRect(hwnd,c.byref(rect))
    x,y=rect.right,rect.bottom
    src=w.HDC(u.GetDC(hwnd));dc=w.HDC(g.CreateCompatibleDC(src))
    bmp=w.HBITMAP(g.CreateCompatibleBitmap(src,x,y));prev=w.HANDLE(g.SelectObject(dc,bmp))
    u.UpdateWindow(hwnd)
    buf=c.create_string_buffer(x*y*4)
    header=(c.c_int*11)(40,x,-y,1+(32<<16))
    # DWM can still show the initial, empty frame during window animations.
    deadline=time.monotonic()+2
    while True:
        c.windll.dwmapi.DwmFlush()
        assert u.PrintWindow(hwnd,dc,3)
        g.SelectObject(dc,prev)
        assert g.GetDIBits(dc,bmp,0,y,buf,c.byref(header),0)==y
        im=Image.frombytes('RGB',(x,y),buf.raw,'raw','BGRX')
        rendered = len(im.getcolors(1000000)) > 12
        if rendered or time.monotonic()>deadline:break
        g.SelectObject(dc,bmp)
        time.sleep(.03)
    im.save(filename);print(filename,im.size,'rendered')
    assert rendered, 'Incomplete render'
    g.DeleteObject(bmp);g.DeleteDC(dc);u.ReleaseDC(hwnd,src)
    return im
def click(hwnd,x,y):
    scale=u.GetDpiForWindow(hwnd)/96
    point=round(x*scale)+(round(y*scale)<<16)
    u.SendMessageW(hwnd,0x201,1,point)
    u.SendMessageW(hwnd,0x202,0,point)

def require_default_dashboard(hwnd):
    rect=w.RECT()
    scale=u.GetDpiForWindow(hwnd)/96
    assert u.GetClientRect(hwnd,c.byref(rect))
    size=round(rect.right/scale),round(rect.bottom/scale)
    assert size==(880,680), ('Expected default 880×680 logical client area',size)
    return size[0]

class GuiInfo(c.Structure):
    _fields_=[('size',w.DWORD),('flags',w.DWORD),('active',w.HWND),('focus',w.HWND),
              ('other',w.HWND*4),('caret',w.RECT)]

def focus():
    info=GuiInfo(c.sizeof(GuiInfo))
    assert u.GetGUIThreadInfo(u.GetWindowThreadProcessId(main,None),c.byref(info))
    return info.focus

def assert_no_backdrop():
    # FindWindowW also finds hidden windows: a transparent overlay is a regression too.
    assert not u.FindWindowW(None,'PulseBridge Backdrop'), 'unexpected notification backdrop'

def wait_hidden():
    deadline=time.monotonic()+.6
    while u.IsWindowVisible(popup) and time.monotonic()<deadline:time.sleep(.005)
    assert not u.IsWindowVisible(popup)
    assert_no_backdrop()

def preview_path(burst=False,closing=False):
    rect=w.RECT()
    frames=[]
    started=time.monotonic()
    while time.monotonic()-started<.43:
        assert_no_backdrop()
        if not u.IsWindowVisible(popup):
            assert closing
            break
        if burst and time.monotonic()-started>.065:
            test_preview()
            burst=False
        assert u.GetWindowRect(popup,c.byref(rect))
        frame=(rect.top,rect.right-rect.left,rect.bottom-rect.top)
        if not frames or frame!=frames[-1][1:]:frames.append((round((time.monotonic()-started)*1000),*frame))
        time.sleep(.004)
    if closing:
        elapsed=round((time.monotonic()-started)*1000)
        assert not u.IsWindowVisible(popup)
        if motion.value:assert 155<=elapsed<300 and len(frames)>=3,(elapsed,frames)
        print('PASS: reverse transition, hidden at',elapsed,'ms')
    else:assert frames and u.IsWindowVisible(popup)
    assert_no_backdrop()
    for col in range(1,4):
        series=[f[col] for f in frames]
        assert series==sorted(series,reverse=(col==1)!=closing),frames
    return frames

assert not window('PulseBridge'), 'Close existing instance before testing'
Path('target').mkdir(exist_ok=True)
exe=Path('dist/PulseBridge.exe').resolve()
app=subprocess.Popen([str(exe),'--ui-test'])
try:
    assert u.WaitForInputIdle(w.HANDLE(app._handle),6000)==0
    # GDI+ can have an idle worker before the main window has been shown.
    deadline=time.monotonic()+5
    while time.monotonic()<deadline:
        main,popup=window('PulseBridge'),window('PulseBridge Preview')
        if main and popup and u.IsWindowVisible(main):break
        time.sleep(.01)
    assert main and popup and u.IsWindowVisible(main)
    width=require_default_dashboard(main)
    assert_no_backdrop()
    scale=u.GetDpiForWindow(main)/96
    def pixel(im,x,y): return im.getpixel((round(x*scale),round(y*scale)))
    def go(x,y):click(main,x,y);time.sleep(.23)
    time.sleep(.2)
    def hit(x,y):
        pt=w.POINT(round(x*scale),round(y*scale))
        assert u.ClientToScreen(main,c.byref(pt))
        return u.SendMessageW(main,0x84,0,(pt.x&0xffff)|((pt.y&0xffff)<<16))
    assert hit(457,25)==2 and hit(36,94)==1, 'caption drag vs. pair button'
    print('PASS: draggable title area excludes pairing control')
    def window_icons():
        handles=tuple(u.SendMessageW(main,0x7f,kind,0) for kind in (0,1))
        assert all(handles) and handles[0]!=handles[1],handles
        return handles
    previous=window_icons()
    for index,name,color in [(1,'green',(0,131,108)),(2,'violet',(116,82,207)),(0,'ui',(7,107,217))]:
        go(36,600)
        go(387,164+index*90)
        if index==0:save(main,'target/appearance.png')
        go(36,158)
        im=save(main,'target/'+name+'.png')
        active=tuple(round(255+(channel-255)*.11) for channel in color)
        assert pixel(im,width-170,152)==active, 'active device uses a light theme tint across the row'
        assert pixel(im,width-90,642)==(255,255,255) and pixel(im,width-90,672)!=(255,255,255),'summary bottom margin'
        assert pixel(im,width-62,69)==color,(color,pixel(im,width-62,69))
        assert pixel(im,width-46,69)==(255,255,255), 'switch should be on'
        assert pixel(im,36,80)==color,('pair button',pixel(im,36,80),color)
        assert max(abs(a-b) for a,b in zip(pixel(im,36,36.3),color))<18,('logo',pixel(im,36,36.3),color)
        assert min(pixel(im,44,38.6))>215,'white signal dot'
        handles=window_icons()
        assert not set(previous).intersection(handles)
        previous=handles
    print('PASS: sidebar logo, pairing button and both window icons track all three themes')
    go(36,202);save(main,'target/notifications.png')
    initial_focus=focus();foreground=u.GetForegroundWindow()
    click(main,width-106,254);assert u.IsWindowVisible(popup)
    assert focus()==popup.value,'popup missing first-frame focus'
    if foreground==main.value:assert u.GetForegroundWindow()==popup.value
    print('PASS: first-frame UI thread focus; panel is system foreground:',u.GetForegroundWindow()==popup.value)
    time.sleep(.045);click(popup,304,22);wait_hidden()
    if initial_focus==main.value:assert focus()==main.value,'restore previous app focus'
    print('PASS: preview from settings, close during entrance')
    click(main,width-106,344);time.sleep(.43)
    assert u.IsWindowVisible(popup)
    def bounds():
        rect=w.RECT();assert u.GetWindowRect(popup,c.byref(rect))
        return rect.left,rect.top,rect.right,rect.bottom
    folded=bounds()
    compact=save(popup,'target/preview-folded.png')
    click(popup,252,22);time.sleep(.26)
    opened=bounds()
    assert_no_backdrop()
    expanded=save(popup,'target/preview-expanded.png')
    assert opened[1]<folded[1] and opened[0]==folded[0] and opened[2:]==folded[2:]
    click(popup,71,81);time.sleep(.25);assert u.IsWindowVisible(popup)
    click(popup,252,22);time.sleep(.25);assert bounds()==folded
    u.SendMessageW(main,0x111,17,0)
    def key(k):u.SendMessageW(popup,0x100,k,0)
    key(13);time.sleep(.26)
    top=save(popup,'target/preview-link.png')
    assert top.height>expanded.height and top.height<=320*scale+1
    u.SendMessageW(popup,0x20a,(-120&65535)<<16,0)
    moved=save(popup,'target/preview-wheel.png')
    key(35);end=save(popup,'target/preview-end.png')
    assert top.tobytes()!=moved.tobytes()!=end.tobytes()
    key(36);assert top.tobytes()==save(popup,'target/preview-home.png').tobytes()
    u.SendMessageW(main,0x111,5,0);assert bounds()[1]>folded[1]
    key(27);wait_hidden()
    print('PASS: expand from settings, stable bottom, collapse, keyboard and wheel scrolling, replacement')
    go(width-106,434);save(main,'target/apps.png')
    def demo(cmd):u.SendMessageW(main,0x111,cmd,0)
    demo(13);time.sleep(.45);assert u.IsWindowVisible(popup)
    wechat=save(popup,'target/app-wechat.png')
    assert pixel(wechat,20,16)[1]>pixel(wechat,20,16)[0]+90
    go(width-90,156);assert not u.IsWindowVisible(popup)
    assert_no_backdrop()
    save(main,'target/apps-blocked.png')
    demo(13);assert not u.IsWindowVisible(popup),'WeChat blocked'
    demo(14);time.sleep(.45);assert u.IsWindowVisible(popup)
    mail=save(popup,'target/app-mail.png');assert pixel(mail,20,16)[2]>pixel(mail,20,16)[0]+90
    demo(13);assert save(popup,'target/app-unchanged.png').tobytes()==mail.tobytes()
    demo(17);save(popup,'target/app-sms.png')
    key(27);wait_hidden();go(width-90,156)
    demo(13);time.sleep(.45);assert u.IsWindowVisible(popup)
    key(27);wait_hidden()
    demo(18);time.sleep(.45);save(popup,'target/app-unknown.png');key(27);wait_hidden()
    save(main,'target/apps-discovered.png');go(width-90,156);demo(18);assert not u.IsWindowVisible(popup)
    u.SendMessageW(main,0x20a,(-120&65535)<<16,0);time.sleep(.2)
    go(width-90,156);demo(13);assert not u.IsWindowVisible(popup)
    go(width-90,156);go(114,67)
    print('PASS: source-specific icons, suppression, active dismissal, restore, discovery and scrolled row targeting')
    go(36,246);save(main,'target/connection.png')
    go(36,158);go(36,647)
    opened_nav=save(main,'target/navigation-open.png');assert pixel(opened_nav,170,145)==(255,255,255)
    assert pixel(opened_nav,width-62,69)==color,'expanded navigation keeps the notification switch'
    go(100,647);go(width-224,69);go(width-329,69)
    def test_preview(): u.SendMessageW(main,0x111,5,0)
    test_preview();assert u.IsWindowVisible(popup)
    motion=c.c_int()
    assert u.SystemParametersInfoW(4162,0,c.byref(motion),0)
    frames=preview_path(burst=True)
    if motion.value:
        assert all(len({f[col] for f in frames})>=3 for col in (1,2)),frames
        assert abs(frames[0][2]/frames[-1][2]-.97)<.008,frames
        dy=frames[0][1]-frames[-1][1]-(frames[-1][3]-frames[0][3])//2
        assert abs(dy-8*scale)<=1,frames
    else:assert len(frames)==1
    print('PASS: rise and zoom without backdrop during burst (ms, top, width, height)',frames)
    small=save(popup,'target/preview.png')
    assert abs(small.width-328*scale)<=1 and abs(small.height-94*scale)<=1
    short_rect=w.RECT();assert u.GetWindowRect(popup,c.byref(short_rect))
    work=w.RECT();assert u.SystemParametersInfoW(48,0,c.byref(work),0)
    margin=work.right-short_rect.right
    assert margin==work.bottom-short_rect.bottom==int(10*scale+.5),margin
    assert len({pixel(small,x,y) for x in (160,210,265) for y in (8,31,56,86)})==1,'uneven panel tint'
    assert pixel(small,160,8)==(245,247,250)
    print('PASS: uniform panel fill, right and bottom inset (px)',margin)
    u.SendMessageW(main,0x111,13,0)
    assert len(preview_path())==1,'replacement should not restart the animation'
    long_rect=w.RECT();assert u.GetWindowRect(popup,c.byref(long_rect))
    assert short_rect.bottom==long_rect.bottom and short_rect.right==long_rect.right
    large=save(popup,'target/preview-long.png')
    assert small.width==large.width and abs(large.height-116*scale)<=1
    assert large.crop((round(14*scale),round(83*scale),round(270*scale),round(101*scale))).convert('L').getextrema()[0]<150
    print('PASS: one and two lines anchored to the same bottom-right corner')
    u.SendMessageW(main,0x111,15,0)
    sample=save(popup,'target/preview-type.png')
    assert sample.size==small.size
    def text_bounds(top,bottom):
        area=sample.crop((round(15*scale),round(top*scale),round(312*scale),round(bottom*scale)))
        box=area.convert('L').point(lambda v:255 if v<155 else 0).getbbox()
        assert box
        return box[2]-box[0],box[3]-box[1]
    title,body=text_bounds(39,61),text_bounds(61,83)
    assert abs(title[1]-body[1])<=2 and abs(title[0]/5-14*scale)<1.5,(title,body)
    print('PASS: notification title and body glyph bounds (px)',title,body)
    u.SendMessageW(main,0x111,14,0)
    empty=save(popup,'target/preview-empty.png')
    assert empty.size==small.size
    assert empty.crop((round(16*scale),round(61*scale),round(130*scale),round(82*scale))).convert('L').getextrema()[0]<140
    print('PASS: empty body fallback and long title in compact size')
    key(32);time.sleep(.27);assert bounds()[1]<short_rect.top
    save(popup,'target/preview-title-expanded.png')
    key(32);time.sleep(.27);assert bounds()[1]==short_rect.top
    click(popup,304,22);reverse=preview_path(closing=True)
    Path('target/preview-motion.csv').write_text('phase,ms,top,width,height\n'+''.join(
        label+','+','.join(map(str,f))+'\n' for label,path in [('open',frames),('close',reverse)] for f in path))
    test_preview();time.sleep(.43);u.SendMessageW(popup,0x100,27,0);time.sleep(.09)
    test_preview();time.sleep(.43);assert u.IsWindowVisible(popup)
    assert_no_backdrop()
    u.SendMessageW(popup,0x100,13,0);wait_hidden()
    print('PASS: incoming notification reverses exit; panel Esc and Enter')
    test_preview();assert u.IsWindowVisible(popup)
    click(main,width-56,69);assert not u.IsWindowVisible(popup)
    test_preview();assert not u.IsWindowVisible(popup)
    if motion.value:
        time.sleep(.023)
        mid=save(main,'target/switch-mid.png')
    time.sleep(.24)
    muted=save(main,'target/muted.png')
    assert pixel(muted,width-62,69)==(255,255,255) and pixel(muted,width-46,69)!=(255,255,255)
    if motion.value:
        def knob(img):
            xs=[x for x in range(round((width-70)*scale),round((width-38)*scale)) if img.getpixel((x,round(69*scale)))==(255,255,255)]
            return round((min(xs)+max(xs))/(2*scale),1)
        centers=list(map(knob,[im,mid,muted]))
        assert centers[0]>centers[1]>centers[2],centers
        print('PASS: switch thumb centers (DIP)',centers)
    click(main,width-56,69);test_preview();assert u.IsWindowVisible(popup)
    u.SendMessageW(main,0x100,27,0);wait_hidden()
    test_preview();u.SendMessageW(main,0x111,9,0);wait_hidden()
    print('PASS: close button, disable and enable popups, Escape, menu dismiss')
    test_preview()
    u.SendMessageW(main,0x2b1,7,0);assert not u.IsWindowVisible(popup)
    assert_no_backdrop()
    test_preview();assert not u.IsWindowVisible(popup)
    u.SendMessageW(main,0x2b1,8,0);test_preview();assert u.IsWindowVisible(popup)
    click(popup,45,48);wait_hidden()
    tutorial = window('PulseBridge · 使用教程')
    assert tutorial and not u.IsWindowVisible(tutorial)
    for close in ('button','escape','cross'):
        if close=='escape':u.SendMessageW(main,0x100,0x70,0)
        else:click(main,36,556)
        deadline=time.monotonic()+2
        while not u.IsWindowVisible(tutorial) and time.monotonic()<deadline:time.sleep(.01)
        assert u.IsWindowVisible(tutorial)
        assert not u.FindWindowW('#32770','PulseBridge · 使用教程')
        if close=='button':
            im=save(tutorial,'target/tutorial.png')
            assert pixel(im,10,10)==(255,255,255)
            assert pixel(im,102,442)==(7,107,217)
            click(tutorial,220,442)
        elif close=='escape':u.SendMessageW(tutorial,0x100,27,0)
        else:click(tutorial,407,38)
        assert not u.IsWindowVisible(tutorial)
    print('PASS: light tutorial, F1, confirmation, Escape and close button')
    click(main,width-138,26)
    deadline=time.monotonic()+3
    while time.monotonic()<deadline:
        menu=w.HWND(u.FindWindowW('#32768',None))
        pid=w.DWORD()
        if menu and u.GetWindowThreadProcessId(menu,c.byref(pid)) and pid.value==app.pid and u.IsWindowVisible(menu):break
        time.sleep(.015)
    assert menu and pid.value==app.pid
    try:
        handle=w.HMENU(u.SendMessageW(menu,0x1e1,0,0))  # MN_GETHMENU
        label=c.create_unicode_buffer(128)
        assert u.GetMenuStringW(handle,3,label,len(label),0)
        assert label.value=='配对新 iPhone',label.value
        u.GetSubMenu.restype=w.HMENU
        themes=w.HMENU(u.GetSubMenu(handle,2))
        assert themes and u.GetMenuItemCount(themes)==3
        for i,expected in enumerate(['海蓝','青绿','紫罗兰']):
            assert u.GetMenuStringW(themes,20+i,label,len(label),0) and label.value==expected
        save(menu,'target/more-menu.png')
        print('PASS: More menu contains the pairing command shown in tutorial')
    finally:
        u.SendMessageW(main,0x1f,0,0) # WM_CANCELMODE
    for cmd,title,img in [(8,'运行监控与诊断','details')]:
        u.PostMessageW(main,0x111,cmd,0)
        deadline=time.monotonic()+4
        while time.monotonic()<deadline:
            dlg=w.HWND(u.FindWindowW('PulseBridge.Diagnostics.1',None))
            if dlg and u.IsWindowVisible(dlg):break
            time.sleep(.025)
        assert dlg and u.IsWindowVisible(dlg)
        assert u.GetWindowThreadProcessId(dlg,None)==u.GetWindowThreadProcessId(main,None)
        u.SendMessageW(main,0x111,cmd,0)
        assert u.FindWindowW('PulseBridge.Diagnostics.1',None)==dlg.value
        caption=c.create_unicode_buffer(128)
        assert u.GetWindowTextW(dlg,caption,len(caption)) and caption.value.startswith('PulseBridge · '+title+' · ')
        assert u.IsWindowEnabled(main)
        save(dlg,'target/'+img+'.png')
        for _ in range(3):u.SendMessageW(dlg,0x100,9,0)
        u.SendMessageW(dlg,0x100,13,0)
        save(dlg,'target/diagnostics-notifications.png')
        assert u.PostMessageW(dlg,0x10,0,0)
        deadline=time.monotonic()+3
        while (u.IsWindow(dlg) or not u.IsWindowEnabled(main)) and time.monotonic()<deadline:
            time.sleep(.015)
        assert not u.IsWindow(dlg) and u.IsWindowEnabled(main)
        assert u.WaitForInputIdle(w.HANDLE(app._handle),2000)==0
    print('PASS: tutorial and details dialogs')
    u.SendMessageW(main,0x111,16,0);time.sleep(.43)
    assert u.IsWindowVisible(popup) and bounds()==folded,('before expansion',bounds(),folded)
    key(13);time.sleep(.25)
    assert u.IsWindowVisible(popup) and bounds()==opened,('after expansion',bounds(),opened)
    time.sleep(6.75);assert u.IsWindowVisible(popup) and bounds()==opened,('timeout',bounds(),opened)
    key(13);time.sleep(.25);assert bounds()==folded
    deadline=time.monotonic()+8
    while u.IsWindowVisible(popup) and time.monotonic()<deadline:
        time.sleep(.05)
    assert not u.IsWindowVisible(popup)
    assert_no_backdrop()
    print('PASS: timeout paused while expanded, resumed on collapse')
    go(width-60,28);assert u.IsZoomed(main)
    rect=w.RECT();u.GetClientRect(main,c.byref(rect))
    go(rect.right/scale-60,28);assert not u.IsZoomed(main)
    require_default_dashboard(main)
    click(main,width-96,28);assert u.IsIconic(main)
    u.SendMessageW(main,0x111,10,0);assert not u.IsIconic(main)
    click(main,width-24,28)
    deadline=time.monotonic()+2
    while u.IsWindowVisible(main) and time.monotonic()<deadline:time.sleep(.01)
    assert not u.IsWindowVisible(main)
    subprocess.run([str(exe),'--ui-test'],timeout=4,check=True)
    assert u.IsWindowVisible(main)
    u.SendMessageW(main,0x111,7,0);assert app.wait(timeout=5)==0
    print('PASS: dashboard, synthetic popup, lock suppression, unlock, dismiss, tray hide, single-instance restore, exit')
finally:
    if app.poll() is None:app.terminate()

for offline in (False,True):
    app=subprocess.Popen([str(exe),'--ui-test','--reduce-motion']+(['--offline'] if offline else ['--multiple']))
    try:
        deadline=time.monotonic()+5
        while time.monotonic()<deadline:
            main,popup=window('PulseBridge'),window('PulseBridge Preview')
            if main and popup and u.IsWindowVisible(main):break
            time.sleep(.01)
        assert main and popup and u.IsWindowVisible(main)
        width=require_default_dashboard(main)
        time.sleep(.2)
        if offline:
            im=save(main,'target/offline.png')
            assert pixel(im,105,102)==(132,139,155)
            assert pixel(im,36,80)==(7,107,217)
            click(main,36,94)
            time.sleep(.12)
            im=save(main,'target/pairing.png')
            assert pixel(im,105,102)==(217,130,11)
            assert pixel(im,36,80)==(23,24,28)
            print('PASS: offline -> pairing via primary action (synthetic, no wizard)')
        else:
            im=save(main,'target/multiple.png')
            assert pixel(im,500,132)==(255,255,255),'second device card'
            go(width-413,69)
            scrolled=save(main,'target/scrolled.png')
            assert pixel(scrolled,200,132)==(255,255,255) and pixel(im,200,132)==active
            u.SendMessageW(main,0x20a,120<<16,0);time.sleep(.12)
            restored=save(main,'target/scroll-return.png')
            assert pixel(restored,200,132)==pixel(im,200,132)
            print('PASS: page down and mouse wheel restore the active row')
            go(36,647)
            expanded=save(main,'target/multiple-expanded.png')
            assert pixel(expanded,width-62,69)==color
            go(width-347,69)
            assert pixel(save(main,'target/multiple-expanded-next.png'),330,132)==(255,255,255)
            go(100,647)
            go(width-224,69)
            im=save(main,'target/filtered.png')
            assert pixel(im,500,132)==active,'active device fills the row'
            test_preview();assert u.IsWindowVisible(popup)
            assert len(preview_path())==1
            u.SendMessageW(main,0x111,16,0);key(32);assert bounds()==opened
            key(32);assert bounds()==folded
            for key in [9]*12+[32]:u.SendMessageW(main,0x100,key,0)
            assert not u.IsWindowVisible(popup)
            im=save(main,'target/reduced-motion.png')
            assert pixel(im,width-62,69)==(255,255,255)
            print('PASS: reduced motion, no popup movement; Tab + Space toggles switch')
            u.SendMessageW(main,0x100,13,0)
            test_preview();assert u.IsWindowVisible(popup)
            u.SendMessageW(main,0x100,27,0)
            process=w.HANDLE(app._handle)
            before=u.GetGuiResources(process,0)
            for _ in range(20):
                test_preview();u.SendMessageW(popup,0x100,32,0)
                assert not u.IsWindowVisible(popup)
                assert_no_backdrop()
            for _ in range(60):
                u.InvalidateRect(main,None,0);u.UpdateWindow(main)
            after=u.GetGuiResources(process,0)
            assert 0<after<=before+2,(before,after)
            print('PASS: Enter and GDI object count after 20 popups and 60 repaints',before,after)
            before=u.GetGuiResources(process,1)
            for theme in [1,2,0]*10:
                u.SendMessageW(main,0x111,20+theme,0)
                window_icons()
            after=u.GetGuiResources(process,1)
            assert 0<after<=before+2,(before,after)
            print('PASS: USER object count after 30 theme changes',before,after)
        u.SendMessageW(main,0x111,7,0);assert app.wait(timeout=5)==0
    finally:
        if app.poll() is None:app.terminate()
