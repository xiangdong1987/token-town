from PIL import Image
import sys
O=(59,36,20,255)       # outline
def new(w,h): return Image.new('RGBA',(w,h),(0,0,0,0))
def px(im,x,y,c):
    if 0<=x<im.width and 0<=y<im.height: im.putpixel((x,y),c)
def rect(im,x,y,w,h,c):
    for i in range(w):
        for j in range(h): px(im,x+i,y+j,c)

# ---------- launch pad (32x48), anchor (16,38) ----------
pad=new(32,48)
TOP=(190,186,176,255); TOP2=(214,210,198,255); SIDE_L=(128,122,116,255); SIDE_R=(98,93,90,255)
YEL=(240,190,60,255); SCORCH=(92,84,80,255)
cx,cy=16,38
# slab top: diamond half-width 13, half-height 6
def half(dy): return max(0,13-2*abs(dy))
for dy in range(-6,7):
    hw=half(dy)+1
    for x in range(cx-hw,cx+hw): px(pad,x,cy+dy,TOP)
# slab thickness (3px) under the lower edge
for dy in range(0,7):
    hw=half(dy)+1
    for t in range(1,4):
        for x in range(cx-hw,cx): px(pad,x,cy+dy+t,SIDE_L) if pad.getpixel((x,min(47,cy+dy+t)))[3]==0 else None
        for x in range(cx,cx+hw): px(pad,x,cy+dy+t,SIDE_R) if pad.getpixel((x,min(47,cy+dy+t)))[3]==0 else None
# highlight + hazard marks on the top
for dy in range(-5,-2):
    hw=half(dy)
    for x in range(cx-hw+1,cx+hw-1): px(pad,x,cy+dy,TOP2)
for dx,dy in [(-9,0),(-8,0),(8,0),(9,0),(-1,5),(0,5),(-1,-5),(0,-5)]: px(pad,cx+dx,cy+dy,YEL)
# scorch ring where the rocket sits
for dx,dy in [(-3,0),(-2,-1),(-1,-1),(0,-1),(1,-1),(2,0),(1,1),(0,1),(-1,1),(-2,1)]: px(pad,cx+1+dx,cy+dy,SCORCH)
# outline of slab
def outline(im):
    src=im.copy()
    for y in range(im.height):
        for x in range(im.width):
            if src.getpixel((x,y))[3]==0:
                for a,b in ((1,0),(-1,0),(0,1),(0,-1)):
                    u,v=x+a,y+b
                    if 0<=u<im.width and 0<=v<im.height and src.getpixel((u,v))[3]!=0:
                        im.putpixel((x,y),O); break
outline(pad)
# tower: red lattice, left-back of the pad
RED=(196,62,48,255); RED_D=(140,40,34,255); RED_L=(232,104,80,255)
tx=6; ty0=11; ty1=36
tower=new(32,48)
rect(tower,tx,ty0,1,ty1-ty0,RED_L); rect(tower,tx+4,ty0,1,ty1-ty0,RED_D)
for y in range(ty0,ty1,5):
    rect(tower,tx,y,5,1,RED)
    for i in range(1,4): px(tower,tx+i,y+i,RED)          # diagonal brace
    for i in range(1,4): px(tower,tx+4-i,y+i,RED_D) if (y//5)%2 else None
rect(tower,tx,ty1-1,5,1,RED_D)
# top cap + beacon
rect(tower,tx-1,ty0-1,7,1,RED_D); px(tower,tx+2,ty0-2,(255,220,110,255)); px(tower,tx+2,ty0-3,(255,220,110,255))
# service arms toward the rocket
rect(tower,tx+5,17,4,1,RED); rect(tower,tx+5,27,4,1,RED)
outline(tower)
pad.alpha_composite(tower)
pad.save('launchpad.png')

# ---------- rocket (16x32), anchor = bottom centre ----------
r=new(16,32)
K=(34,34,40,255); K2=(58,60,68,255); K3=(20,20,24,255)      # black heat-shield tiles
ST=(196,202,210,255); ST2=(236,240,244,255); ST_D=(138,144,154,255)  # stainless steel
NOZ=(70,62,62,255)
# rounded nose: steel on the lit (left) side, black tiles on the right
y=3
for x0,w in [(7,2),(6,4),(6,4),(5,6),(5,6)]:
    for i in range(w):
        px(r,x0+i,y,K2 if i < w//2 else K)
    px(r,x0,y,ST); y+=1
# body: x 5..10, y 8..26
for yy in range(8,27):
    px(r,5,yy,ST); px(r,6,yy,K2); px(r,7,yy,K2)
    px(r,8,yy,K2); px(r,9,yy,K); px(r,10,yy,K3)
# tile seams on the black side, weld rings on the steel side
for yy in (11,15,19,23):
    px(r,9,yy,K2); px(r,6,yy,K); px(r,7,yy,K); px(r,5,yy,ST_D)
# forward flaps
for yy,w in [(8,1),(9,2),(10,2),(11,1)]:
    rect(r,5-w,yy,w,1,K2); rect(r,11,yy,w,1,K)
# aft flaps
for yy,w in [(20,1),(21,2),(22,3),(23,3),(24,3),(25,3),(26,3)]:
    rect(r,5-w,yy,w,1,K2); rect(r,11,yy,w,1,K)
    px(r,5-w,yy,ST_D)
# engine skirt
rect(r,6,27,4,1,NOZ); px(r,6,27,(110,100,98,255))
outline(r)
r=r.crop((0,0,16,29))
r.save('rocket.png')

# preview: pad with rocket seated, x10
pv=new(32,48); pv.alpha_composite(pad); pv.alpha_composite(r,(9,10))
bg=Image.new('RGBA',(32*3,48),(110,170,80,255))
bg.alpha_composite(pad,(0,0)); bg.alpha_composite(r,(40,10)); bg.alpha_composite(pv,(64,0))
bg.resize((32*3*8,48*8),Image.NEAREST).save('preview.png')
