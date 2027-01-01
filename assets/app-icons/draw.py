"""Draws `apps/*/icon.svg`: small dials, dark and lit from below.

    python3 assets/app-icons/draw.py [--into FOLDER]
    cargo run -p bake

An app is a function in `APPS`. The picture is 1024 wide, and everything cuts it
to a disc. What's in `live` is only there where nobody knows better: a knob
draws that itself, in `App::live`, as things are right now. It has the whole
screen for it, so a place there is 1024/360 of that here.

What makes these work: one color that only that app has, one ring, one thing in
the middle. Look at them at 40 pixels and in gray.
"""
import sys
from math import cos, radians, sin
from pathlib import Path

# How far from the middle a ring is, and how wide.
R,WIDE=424,84
WHITE='#ffffff'

# Light, the color itself, deep, and nearly black.
COLORS={
    'radio':('#ff9a6b','#ff4a3d','#c4103a','#2a070e'),
    'sonos':('#dfe6f2','#8f9db6','#465066','#12151c'),
    'spotify':('#7ef59a','#1ed760','#078a3c','#04200f'),
    'podcasts':('#8af5e0','#14cdb6','#067a80','#04201f'),
    'ambiance':('#b9a8ff','#6b55ff','#2f1fb4','#0e0a2c'),
    'timer':('#ffd06a','#ff9416','#e85400','#2a1403'),
    'alarm':('#ffb0c6','#ff4b88','#cf1462','#2b0716'),
    'lights':('#fff0a8','#ffc42e','#f08a00','#2a1b02'),
    'departures':('#9fe0ff','#2b93ff','#0a52d8','#04142e'),
    'slip':('#eeb0ff','#b04dff','#6a14c8','#1a062c'),
    'assistant':('#ffb3d6','#a45cff','#3a45f0','#130a2c'),
    'settings':('#f0f3f8','#a9b1c0','#5d6676','#15171c'),
}

# Angles are clockwise from the top.
at=lambda a,r: (512+r*sin(radians(a)),512-r*cos(radians(a)))
place=lambda a,r: '%.1f %.1f'%at(a,r)
n=lambda v: f'{v:.1f}'.removesuffix('.0')
circle=lambda x,y,r,color,alpha=1: f'<circle cx="{n(x)}" cy="{n(y)}" r="{n(r)}" fill="{color}"'+(f' fill-opacity="{alpha}"' if alpha<1 else '')+'/>'
box=lambda x,y,w,h,r,color: f'<rect x="{n(x-w/2)}" y="{n(y-h/2)}" width="{w}" height="{h}" rx="{r}" fill="{color}"/>'
path=lambda d,color: f'<path fill-rule="evenodd" d="{d}" fill="{color}"/>'
def line(d,wide,color,alpha=1):
    seen=f' stroke-opacity="{alpha}"' if alpha<1 else ''
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{wide}" stroke-linecap="round" stroke-linejoin="round"{seen}/>'
def circled(r,wide,color,alpha=1):
    return f'<circle cx="512" cy="512" r="{r}" fill="none" stroke="{color}" stroke-width="{wide}" stroke-opacity="{alpha}"/>'
def arc(a,b,color,wide=WIDE,alpha=1):
    return line(f'M{place(a,R)}A{R} {R} 0 {int(b-a>180)} 1 {place(b,R)}',wide,color,alpha)
def spoke(a,near,far,wide,color,alpha=1):
    return line(f'M{place(a,near)}L{place(a,far)}',wide,color,alpha)
def dots(r,color,alpha=1,some=lambda a: True):
    return ''.join(circle(*at(i*6,R),r,color,alpha) for i in range(60) if some(i*6))
def rounded(pts,r):
    """A polygon, each corner a curve that starts `r` before it."""
    d=''
    for i,(x,y) in enumerate(pts):
        ends=[]
        for px,py in (pts[i-1],pts[(i+1)%len(pts)]):
            k=r/((px-x)**2+(py-y)**2)**.5; ends.append(f'{x+(px-x)*k:.1f} {y+(py-y)*k:.1f}')
        d+=f'{"L" if d else "M"}{ends[0]}Q{x:.1f} {y:.1f} {ends[1]}'
    return d+'Z'

# From the fonts in `assets/fonts`, 1000 to the em: how wide, and the outline.
GLYPHS={
    '1':(401,'M260 8Q232 8 213 -12Q194 -32 194 -60V-546L108 -484Q88 -470 66 -474Q42 -478 30 -498Q16 -516 20 -540Q24 -563 43 -576L228 -709Q235 -714 245 -718Q254 -722 268 -722Q294 -722 310 -704Q327 -686 327 -658V-60Q327 -32 307 -12Q288 8 260 8Z'),
    '2':(548,'M100 0Q70 0 49 -20Q28 -40 28 -69Q28 -86 35 -98Q42 -111 51 -120L262 -350Q310 -400 334 -437Q358 -474 358 -512Q358 -554 332 -579Q306 -604 262 -604Q224 -604 200 -585Q174 -566 158 -539Q144 -520 122 -513Q100 -506 79 -516Q55 -527 48 -551Q42 -576 54 -602Q82 -657 138 -693Q194 -730 274 -730Q374 -730 435 -673Q497 -617 497 -526Q497 -468 468 -416Q438 -364 384 -308L214 -121L214 -120H452Q477 -120 495 -102Q512 -84 512 -60Q512 -36 495 -18Q477 0 452 0Z'),
    '3':(549,'M274 14Q207 14 161 -6Q115 -26 85 -58Q56 -90 43 -122Q33 -148 42 -173Q52 -198 74 -207Q96 -217 117 -210Q138 -203 150 -181Q158 -162 173 -144Q188 -126 210 -115Q232 -104 266 -104Q312 -104 344 -134Q376 -164 376 -213Q376 -262 343 -290Q310 -319 252 -319H234Q213 -319 198 -334Q183 -350 183 -371Q183 -392 198 -407Q213 -422 234 -422H249Q300 -422 329 -449Q358 -476 358 -518Q358 -560 331 -586Q305 -611 262 -611Q235 -611 216 -603Q198 -596 185 -582Q172 -568 162 -550Q150 -532 128 -526Q106 -520 86 -531Q64 -542 57 -566Q50 -591 64 -615Q80 -646 109 -672Q138 -698 178 -714Q218 -730 275 -730Q370 -730 430 -679Q489 -628 489 -544Q489 -488 461 -445Q432 -403 382 -386V-384Q442 -366 479 -320Q515 -273 515 -206Q515 -112 448 -49Q380 14 274 14Z'),
    '4':(584,'M408 7Q382 7 363 -12Q344 -31 344 -57V-197L348 -221V-601L405 -550H346L156 -253H396L427 -254H502Q526 -254 543 -238Q560 -220 560 -197Q560 -174 543 -157Q526 -140 502 -140H92Q62 -140 41 -159Q20 -178 20 -207Q20 -218 23 -228Q26 -238 34 -250L314 -684Q324 -702 344 -713Q364 -724 386 -724Q423 -724 447 -699Q471 -674 471 -638V-57Q471 -30 452 -12Q434 7 408 7Z'),
    '5':(570,'M284 14Q220 14 173 -6Q126 -26 94 -60Q64 -92 50 -129Q38 -156 48 -181Q58 -206 82 -216Q104 -225 126 -218Q147 -211 158 -190Q167 -168 182 -148Q198 -130 222 -118Q246 -106 282 -106Q330 -106 366 -140Q401 -175 401 -230Q401 -286 367 -319Q333 -352 281 -352Q251 -352 232 -344Q212 -336 197 -319Q181 -304 158 -302Q135 -300 112 -310Q89 -320 76 -342Q63 -366 67 -396L96 -639Q100 -672 125 -694Q150 -716 183 -716H440Q464 -716 482 -698Q500 -681 500 -656Q500 -632 482 -614Q464 -597 440 -597H202L180 -418L182 -418Q205 -436 238 -447Q270 -458 315 -458Q412 -458 473 -394Q535 -330 535 -231Q535 -124 464 -55Q392 14 284 14Z'),
    '6':(570,'M288 13Q176 13 104 -55Q32 -124 32 -230Q32 -286 55 -341Q78 -396 132 -468L296 -690Q313 -712 339 -717Q365 -722 387 -706Q410 -691 414 -664Q418 -638 400 -616L277 -453L278 -452Q288 -457 304 -460Q320 -463 337 -463Q424 -463 484 -400Q544 -337 544 -238Q544 -129 471 -58Q398 13 288 13ZM288 -106Q342 -106 379 -141Q415 -176 415 -232Q415 -288 379 -323Q344 -358 289 -358Q232 -358 197 -323Q162 -288 162 -232Q162 -177 198 -141Q236 -106 288 -106Z'),
    '9':(570,'M284 -729Q396 -729 467 -661Q538 -592 538 -486Q538 -430 515 -375Q492 -320 438 -248L275 -26Q258 -4 232 1Q206 6 184 -10Q160 -25 157 -52Q153 -78 171 -100L294 -263L293 -264Q282 -259 266 -256Q250 -253 234 -253Q146 -253 86 -316Q26 -379 26 -478Q26 -587 100 -658Q172 -729 284 -729ZM282 -610Q228 -610 192 -575Q156 -540 156 -484Q156 -428 191 -393Q227 -358 282 -358Q338 -358 374 -393Q410 -428 410 -484Q410 -539 372 -575Q336 -610 282 -610Z'),
    'm':(923,'M60 0Q60 0 60 0Q60 0 60 0V-514Q60 -514 60 -514Q60 -514 60 -514H186Q186 -514 186 -514Q186 -514 186 -514V-424L174 -438H190Q211 -479 256 -504Q300 -530 352 -530Q407 -530 449 -504Q491 -479 510 -434Q540 -482 585 -506Q630 -530 685 -530Q775 -530 822 -477Q868 -424 868 -330V0Q868 0 868 0Q868 0 868 0H737Q737 0 737 0Q737 0 737 0V-306Q737 -362 713 -391Q690 -419 641 -419Q594 -419 562 -381Q530 -344 530 -288V0Q530 0 530 0Q530 0 530 0H398Q398 0 398 0Q398 0 398 0V-305Q398 -362 374 -390Q350 -419 302 -419Q255 -419 224 -381Q192 -342 192 -286V0Q192 0 192 0Q192 0 192 0Z'),
    'i':(262,'M65 0Q65 0 65 0Q65 0 65 0V-514Q65 -514 65 -514Q65 -514 65 -514H198Q198 -514 198 -514Q198 -514 198 -514V0Q198 0 198 0Q198 0 198 0ZM132 -600Q98 -600 76 -622Q53 -645 53 -678Q53 -710 76 -732Q98 -754 132 -754Q164 -754 187 -732Q209 -710 209 -678Q209 -645 187 -622Q164 -600 132 -600Z'),
    'n':(598,'M60 0V-514Q60 -514 60 -514Q60 -514 60 -514H186Q186 -514 186 -514Q186 -514 186 -514V-420L172 -438H190Q214 -480 260 -505Q307 -530 358 -530Q444 -530 494 -478Q544 -426 544 -336V0Q544 0 544 0Q544 0 544 0H411Q411 0 411 0Q411 0 411 0V-307Q411 -362 385 -390Q358 -419 307 -419Q258 -419 225 -381Q192 -344 192 -289V0Q192 0 192 0Q192 0 192 0H60Q60 0 60 0Q60 0 60 0Z'),
}
def words(text,x,y,size,color):
    k=size/1000; x-=sum(GLYPHS[c][0] for c in text)*k/2; out=''
    for c in text:
        out+=f'<path fill="{color}" transform="translate({x:.1f} {y}) scale({k:g})" d="{GLYPHS[c][1]}"/>'; x+=GLYPHS[c][0]*k
    return out

class Icon:
    """Lit from below in its own color. Whatever's added later is on top."""
    def __init__(self,app):
        self.light,self.color,self.deep,self.night=COLORS[app]
        self.defs=self.body=''; self.count=0
        self.add(f'<rect width="1024" height="1024" fill="{self.night}"/>')
        self.shine(self.deep,512,1060,900,.75); self.shine(self.color,512,1180,620,.55)
    def add(self,*parts): self.body+=''.join(parts)
    def define(self,tag,inside,**how):
        self.count+=1; i='abcdefghijklmnopqrstuvwxyz'[self.count-1]
        self.defs+=f'<{tag} id="{i}" '+' '.join(f'{k.replace("_","-")}="{v}"' for k,v in how.items())+f'>{inside}</{tag}>'
        return f'url(#{i})'
    def fade(self,colors,start=(0,80),end=(0,944)):
        stops=''.join(f'<stop offset="{i/(len(colors)-1):g}" stop-color="{c}"/>' for i,c in enumerate(colors))
        return self.define('linearGradient',stops,gradientUnits='userSpaceOnUse',x1=n(start[0]),y1=n(start[1]),x2=n(end[0]),y2=n(end[1]))
    def glow(self,stops,x,y,r):
        """`stops` are how far out, the color there, and how much of it."""
        inside=''.join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a:g}"/>' for o,c,a in stops)
        return self.define('radialGradient',inside,gradientUnits='userSpaceOnUse',cx=x,cy=y,r=r)
    def shine(self,color,x,y,r,a):
        self.add(f'<rect width="1024" height="1024" fill="{self.glow([(0,color,a),(.35,color,a*.62),(.7,color,a*.16),(1,color,0)],x,y,r)}"/>')
    def grain(self):
        noise='<feTurbulence type="fractalNoise" baseFrequency=".3" numOctaves="2" seed="4"/><feColorMatrix values="2.2 0 0 0 -.6 2.2 0 0 0 -.6 2.2 0 0 0 -.6 0 0 0 0 1"/>'
        rough=self.define('filter',noise,filterUnits='userSpaceOnUse',x=0,y=0,width=1024,height=1024,color_interpolation_filters='sRGB')
        self.add(f'<rect width="1024" height="1024" filter="{rough}" opacity=".16" style="mix-blend-mode:soft-light"/>')
    def lift(self,*parts,down=8,blur=14,dark=.4,color='#000'):
        """With a soft shadow, or a light of some `color`."""
        inside=f'<feDropShadow dx="0" dy="{down}" stdDeviation="{blur}" flood-color="{color}" flood-opacity="{dark}"/>'
        soft=self.define('filter',inside,filterUnits='userSpaceOnUse',x=-64,y=-64,width=1152,height=1152,color_interpolation_filters='sRGB')
        self.add(f'<g filter="{soft}">',*parts,'</g>')
    def live(self,draw):
        self.add('<g id="live">'); draw(); self.add('</g>')
    def along(self,a,b,wide=WIDE,colors=None):
        """How far it is, and what moves there."""
        self.lift(arc(a,b,self.fade(colors or (self.color,self.light),at(a,R),at(b,R)),wide),down=6,blur=16,dark=.35)
        self.knob(b)
    def knob(self,a):
        self.lift(circle(*at(a,R),58,WHITE),dark=.5); self.add(circle(*at(a,R),24,self.color))
    def number(self,text): self.lift(words(text,512,604,330,WHITE),blur=16,dark=.3)
    def below(self,text): self.add(words(text,512,766,128,self.light))
    def svg(self):
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>{self.defs}</defs>{self.body}</svg>\n'

def radio(i):
    # Which station it's on.
    dark='#5d0a1f'
    i.grain()
    i.lift(line('M322 380L694 190',30,WHITE),circle(706,184,32,WHITE),dark=.3)
    i.lift(box(512,568,648,420,100,WHITE),down=14,blur=22,dark=.45)
    i.add(*(circle(*(c+368-512 if k==0 else c+584-512 for k,c in enumerate(at(a*60/max(r,1),r*46))),17,dark) for r in range(3) for a in range(r*6 or 1)))
    i.add(box(644,492,288,112,40,dark),*(line(f'M{534+k*44} 480V504',12,WHITE,.5) for k in range(6)))
    i.lift(circle(584,668,50,i.color),circle(714,668,50,i.color),down=5,blur=8,dark=.3)
    i.live(lambda: i.add(line('M666 466V518',24,i.color)))

def sonos(i):
    i.grain(); i.add(arc(-135,135,WHITE,alpha=.13)); i.along(-135,-10); i.number('24')

def spotify(i):
    # Theirs, as they want it: https://developer.spotify.com/documentation/design
    logo='M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02zm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2zm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z'
    i.grain(); i.add(circled(R,66,WHITE,.13)); i.along(0,212,66)
    i.add(f'<g transform="translate(236 236) scale(23)">{path(logo,i.color)}</g>')

def podcasts(i):
    i.grain(); i.add(circled(R,66,WHITE,.13)); i.along(0,118,66)
    i.lift(*(box(307+k*82,512,50,h,25,i.light if k<2 else WHITE) for k,h in enumerate((150,290,420,250,340,170))),dark=.3)

def ambiance(i):
    for r,a in ((452,.16),(338,.22),(226,.32)):
        i.add(circle(512,512,r,i.glow([(0,i.light,0),(.62,i.light,a*.25),(1,i.light,a*1.5)],512,512,r)))
    i.grain()
    i.lift(f'<g transform="translate(-28 18)">{path("M610 250A226 226 0 1 0 770 560A190 190 0 0 1 610 250Z","#fff2c4")}</g>',down=0,blur=40,dark=.55,color='#ffe9a0')
    i.add(*(circle(x,y,r,WHITE) for x,y,r in ((690,330,20),(770,430,12),(300,250,13))))

def timer(i):
    i.grain(); i.add(dots(13,WHITE,.3))
    def left():
        i.lift(dots(20,i.color,1,lambda a: a<90),down=4,blur=10)
        i.number('15'); i.below('min')
    i.live(left)

def alarm(i):
    i.grain()
    i.add(*(circle(*at(k*30,410),22,WHITE,.5) for k in range(12) if k%3))
    i.add(*(words(t,x,y,190,WHITE) for t,x,y in (('12',512,242),('3',812,580),('6',512,918),('9',212,580))))
    def hands():
        i.lift(spoke(-56,0,186,62,i.color),spoke(58,0,268,46,i.color),dark=.45); i.lift(circle(512,512,62,WHITE),down=4,blur=8)
    i.live(hands)

def lights(i):
    i.shine('#ffb51c',512,450,470,.8); i.grain(); i.add(arc(-135,135,WHITE,alpha=.13))
    i.add(box(512,712,136,40,20,WHITE),box(512,768,84,36,18,WHITE))
    def lit():
        i.along(-135,38,colors=('#ff7a1a','#ffd75a'))
        i.lift(circle(512,450,182,'#ffe27a'),line('M512 520V600',144,'#ffe27a'),blur=22,dark=.35)
        i.add(line('M430 440A84 84 0 0 1 500 356',26,'#fff8dc'))
    i.live(lit)

def departures(i):
    i.grain(); i.add(dots(13,WHITE,.3))
    def leaves():
        i.lift(dots(20,i.color,1,lambda a: a<72),down=4,blur=10)
        x,y=at(72,R-14)
        i.lift(box(x,y,130,184,52,WHITE)); i.add(box(x,y-28,86,66,22,i.deep),circle(x-26,y+54,14,i.deep),circle(x+26,y+54,14,i.deep))
        i.number('4'); i.below('min')
    i.live(leaves)

def slip(i):
    ring=lambda r,a,b: 'M'+'L'.join(place(30+60*k,r) for k in range(a,b+1))
    i.grain()
    i.add(line(ring(246,2,7),62,i.light,.4)); i.lift(line(ring(398,0,5),88,i.fade((i.light,i.color,i.deep))),blur=16,dark=.35)
    i.lift(path(rounded([(512,396),(612,612),(512,564),(412,612)],32),WHITE),down=6,blur=12)

def assistant(i):
    i.shine('#ff5fa2',120,900,560,.6); i.shine('#3a8bff',930,900,560,.6); i.grain()
    colors=[tuple(int(c[k:k+2],16) for k in (1,3,5)) for c in ('#ff5fa2','#ff9a5a','#ffd25a','#6ee7a8','#5ab6ff','#9a6bff')]
    def between(t):
        k=min(int(t),4); return '#%02x%02x%02x'%tuple(round(a+(b-a)*(t-k)) for a,b in zip(colors[k],colors[k+1]))
    # Both ends first: only those are round.
    i.add(*(circle(*at(a,R),WIDE/2,between(t)) for a,t in ((-135,0),(135,5))))
    i.add(*(f'<path d="M{place(-135+k*5,R)}A{R} {R} 0 0 1 {place(-135+min(k*5+5.4,270),R)}" fill="none" stroke="{between(k*5/53)}" stroke-width="{WIDE}"/>' for k in range(54)))
    i.knob(20)
    i.add(*(circle(x,y,(32,29,23,16)[r],WHITE,(1,.96,.85,.65)[r]) for r in range(4) for x,y in (at(k*60/max(r,1),r*76) for k in range(r*6 or 1))))

def settings(i):
    cog=''.join(spoke(k*36,300,410,116,WHITE) for k in range(10))+circled(286,150,WHITE)
    i.grain()
    i.lift(f'<rect width="1024" height="1024" mask="{i.define("mask",cog,maskUnits="userSpaceOnUse",x=0,y=0,width=1024,height=1024)}" fill="{i.fade((i.light,i.color))}"/>',down=10,blur=20,dark=.45)
    i.lift(circle(512,512,76,WHITE),down=6,blur=10,dark=.35)

APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,slip,assistant,settings)

if __name__=='__main__':
    into=Path(sys.argv[2]) if sys.argv[1:2]==['--into'] else None
    for app in APPS:
        icon=Icon(app.__name__); app(icon)
        to=into/f'{app.__name__}.svg' if into else Path(__file__).parents[2]/'apps'/app.__name__/'icon.svg'
        to.write_text(icon.svg())
