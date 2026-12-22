// Drive only the isolated Xvfb display provided by smoke.sh.
#include <X11/Xlib.h>
#include <X11/extensions/XTest.h>
#include <stdlib.h>
int main(int argc,char **argv){
    Display *d=XOpenDisplay(NULL);
    if(!d) return 1;
    if(argc==3){
        XTestFakeMotionEvent(d,0,atoi(argv[1]),atoi(argv[2]),0);
        XTestFakeButtonEvent(d,1,True,0);
        XTestFakeButtonEvent(d,1,False,40);
    } else {
        Window root=DefaultRootWindow(d),parent,*children;
        unsigned count;
        XQueryTree(d,root,&root,&parent,&children,&count);
        for(unsigned i=0;i<count;i++){
            XWindowAttributes a;
            XGetWindowAttributes(d,children[i],&a);
            if(a.width<400 || a.map_state!=IsViewable)continue;
            XEvent event={0};
            event.xclient.type=ClientMessage;
            event.xclient.window=children[i];
            event.xclient.message_type=XInternAtom(d,"WM_PROTOCOLS",False);
            event.xclient.format=32;
            event.xclient.data.l[0]=XInternAtom(d,"WM_DELETE_WINDOW",False);
            XSendEvent(d,children[i],False,NoEventMask,&event);
        }
    }
    XSync(d,False); XCloseDisplay(d);
}
