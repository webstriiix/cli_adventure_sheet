"""Made-up Adventure Sheets server, for trying the app without a database.

    python3 fake_server.py port [seconds to wait before an answer] [app.apk]

It also has what the app downloads, at /downloads: the themes, and the APK as a new
version of the app.
"""
import hashlib, json, sys, subprocess, tempfile, time, re
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
DELAY=float(sys.argv[2]) if len(sys.argv)>2 else 0
FILES=Path(tempfile.mkdtemp())
subprocess.run([sys.executable,Path(__file__).parent.parent/"themes"/"pack.py",FILES],check=True)
if len(sys.argv)>3:
    apk=Path(sys.argv[3]).read_bytes(); (FILES/"new.apk").write_bytes(apk)
    (FILES/"app.json").write_text(json.dumps(dict(version="99.0.0",file="new.apk",size=len(apk),sha256=hashlib.sha256(apk).hexdigest())))
T="2026-01-01T00:00:00Z"
def cid(n): return "00000000-0000-0000-0000-%012d"%n
def char(n,name,**k):
    c=dict(id=cid(n),user_id=cid(99),name=name,experience_pts=0,race_id=1,subrace_id=None,background_id=1,class_id=1,
      max_hp=69,current_hp=52,temp_hp=0,inspiration=False,notes=None,death_saves_successes=0,death_saves_failures=0,
      cp=0,sp=0,ep=0,gp=13,pp=0,created_at=T,updated_at=T)
    c.update({"str":9,"dex":16,"con":19,"int":20,"wis":14,"cha":16}); c.update(k); return c
CH={c["id"]:c for c in [char(1,"Mira Thornwick",temp_hp=5),char(2,"Tobin the Exceptionally Long-Named of Nowhere",current_hp=0,max_hp=24),char(3,"[DRAFT] Untold",current_hp=7,max_hp=20)]}
def cls(i,n,d,s): return dict(id=i,name=n,source_slug="TST",hit_die=d,proficiency_saves=s,spellcasting_ability="int" if n=="Wizard" else None,caster_progression="full" if n=="Wizard" else None,weapon_proficiencies=["simple"],armor_proficiencies=[],skill_choices={},starting_equipment={},multiclass_requirements=None,class_table=None,additional_spells=None,subclass_title=None,edition=None)
C=[cls(1,"Wizard",6,["int","wis"]),cls(2,"Fighter",10,["str","con"])]
R=[dict(id=1,name="Elf",source_id=1,source_slug="TST",size=["M"],speed=30,ability_bonuses=[],age_description=None,alignment_description=None,skill_proficiencies=None,language_proficiencies=None,trait_tags=[],entries=[{"type":"entries","name":"Long Ears","entries":["You hear well."]}])]
B=[dict(id=1,name="Sage",source_id=1,source_slug="TST",skill_proficiencies=[{"arcana":True,"history":True}],tool_proficiencies=None,language_count=0,starting_equipment=None,entries=["You read a lot.",{"type":"entries","name":"Feature: Library Card","entries":["Libraries let you in."]}])]
# Everything below is made up, only the shapes are those of the real server.
def spell(i,name,level,unit,text,comp=("v","s"),**k): return {**dict(id=i,name=name,source_id=1,source_slug="TST",level=level,school="V",casting_time=[{"number":1,"unit":unit}],range={"type":"point","distance":{"type":"feet","amount":60}},components={c:True for c in comp},duration=[{"type":"instant"}],entries=[text],entries_higher_lvl=None,ritual=False,concentration=False,classes=[{"name":"Wizard"}]),**k}
SP=[spell(1,"Ember Dart",0,"action","A ranged spell attack for {@damage 2d10} Fire damage."),
 spell(2,"Lamp Glow",0,"minute","A lamp lights up."),
 spell(3,"Loud Pop",1,"action","Those close by roll a Constitution saving throw or take {@damage 2d8} Thunder damage."),
 spell(4,"Quick Hop",2,"bonus","You hop 30 feet."),
 spell(5,"Paper Wall",1,"reaction","A wall of paper gives +5 AC."),
 spell(6,"Slow Mist",3,"action","Mist fills the room.",concentration=True,ritual=True,duration=[{"type":"timed","duration":{"type":"minute","amount":10},"concentration":True}])]
def item(i,name,**k): return {**dict(id=i,name=name,source_id=1,source_slug="TST",type=None,rarity="none",weight="1",value_cp=100,damage=None,armor_class=None,properties=[],requires_attune=False,mastery=None,entries=["Made up."],is_magic=False),**k}
IT=[item(1,"Bent Sword",type="M",weight="3",damage={"dmg1":"1d8","dmgType":"S"}),item(2,"Ring of Tea",requires_attune=True,is_magic=True,rarity="rare"),item(3,"Torch")]
FE=[dict(id=1,name="Tea Drinker",source_id=1,source_slug="TST",prerequisite=None,ability=None,has_uses=False,entries=["You drink tea. You gain temporary hit points equal to your level."])]
def feat(i,c,name,level,text): return dict(id=i,name=name,source_slug="TST",class_name=c,level=level,entries=[text],is_subclass_gate=False)
FT={"Wizard":[feat(1,"Wizard","Page Turner",1,"As a Bonus Action, you turn a page.\nOnce you use this feature, you can't use it again until you finish a Long Rest.\nLoose pages:\nA page that you turned stays turned. Others see it lie there, and may wonder who was reading. When the wind turns it back, nothing happens, and you may be a little cross about it for as long as you like.\nThick books:\nA book with more than a thousand pages counts as two books. You can carry one of them under each arm, but then you have no hand left to turn a page with, so somebody else has to do it for you.\nBookmarks:\nYou know three kinds of bookmarks. Ribbon, leaf and ticket are recommended. Whenever you finish a Long Rest, you can swap one of them for another that you found in a book."),feat(2,"Wizard","Neat Handwriting",2,"Others can read your notes.")],
    "Fighter":[feat(3,"Fighter","Firm Grip",1,"You hold on to things.")]}
INV=[dict(id=i,character_id=cid(1),item_id=i,quantity=q,is_equipped=e,is_attuned=False,notes=None) for i,q,e in((1,1,True),(2,1,False),(3,5,False))]
KN=[dict(id=i,character_id=cid(1),spell_id=i,is_prepared=i!=6,source_type="class",source_class_id=1) for i in range(1,7)]
MIRA=cid(1); SLOTS={}; HD={}
# GET /sleep makes the server answer like a host that stopped it, until a browser opens the health check.
ASLEEP=False
CHALLENGE='<!DOCTYPE html><html><head><script src="https://challenges.cloudflare.com/x"></script></head></html>'
class H(BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def out(s,code,body,raw=False):
        b=body if isinstance(body,bytes) else body.encode() if raw else json.dumps(body).encode()
        s.send_response(code); s.send_header("content-length",str(len(b))); s.send_header("content-type","text/plain" if raw else "application/json"); s.end_headers(); s.wfile.write(b)
    def go(s):
        n=int(s.headers.get("content-length") or 0); body=json.loads(s.rfile.read(n) or b"{}") if n else {}
        p=s.path.split("?")[0].removeprefix("/api/v1"); print(s.command,p,flush=True); time.sleep(DELAY)
        if p.startswith("/downloads/"):
            file=FILES/Path(p).name
            return s.out(200,file.read_bytes()) if file.is_file() else s.out(404,{"error":"not here"})
        global ASLEEP
        if p=="/sleep": ASLEEP=True; return s.out(200,"Good night",True)
        if ASLEEP and "Mozilla" in s.headers.get("user-agent",""): ASLEEP=False
        if ASLEEP: return s.out(429,CHALLENGE,True)
        if p=="/check_health": return s.out(200,"Server Good",True)
        if p=="/login":
            if body.get("password")!="secret": return s.out(401,{"error":"Wrong email or password"})
            return s.out(200,{"token":"t","user":{"id":cid(99),"username":"player","email":body["email"],"created_at":T}})
        if s.headers.get("authorization")!="Bearer t": return s.out(401,{"error":"no"})
        lists={"/spells":SP,"/items":IT,"/feats":FE,"/classes":C,"/races":R,"/backgrounds":B,"/characters":list(CH.values())}
        if p in lists: return s.out(200,lists[p])
        if p in("/subraces","/optional-features"): return s.out(200,[])
        m=re.match(r"/classes/(\w+)/TST$",p)
        if m: return s.out(200,{"class":next(c for c in C if c["name"]==m[1]),"features":FT[m[1]],"subclasses":[]})
        m=re.match(r"/characters/([\w-]+)(/.*)?$",p)
        if m and m[1] in CH:
            c=CH[m[1]]; t=m[2] or ""
            if not t:
                if s.command=="PUT": c.update({k:v for k,v in body.items() if k in c})
                return s.out(200,c)
            if t=="/classes": return s.out(200,[dict(class_id=1,class_name="Wizard",class_source="TST",level=5,is_primary=True,subclass_id=None,subclass_name=None),dict(class_id=2,class_name="Fighter",class_source="TST",level=3,is_primary=False,subclass_id=None,subclass_name=None)])
            if t=="/sheet": return s.out(200,dict(spellcasting=[],character_id=c["id"],name=c["name"],total_level=8,proficiency_bonus=3))
            if t=="/death-saves": c["death_saves_successes"]=body["successes"]; c["death_saves_failures"]=body["failures"]; return s.out(200,c)
            if c["id"]==MIRA:
                if t=="/feats": return s.out(200,[dict(id=1,character_id=MIRA,feat_id=1,chosen_ability=None,uses_remaining=None,uses_max=None,recharge_on=None,source_type="background",gained_at_level=1)])
                for path,rows in(("/spells",KN),("/spell-entries",KN),("/inventory",INV)):
                    if t==path: return s.out(200,rows)
                    if t.startswith(path+"/"):
                        row=next((r for r in rows if str(r["id"])==t.split("/")[-1]),None)
                        if row: row.update({k:v for k,v in body.items() if v is not None}); return s.out(200,row)
                if t.startswith("/spell-slots"): 
                    if s.command=="GET": return s.out(200,[dict(character_id=MIRA,slot_level=l,expended=e) for l,e in SLOTS.items()])
                    l=int(t.split("/")[-1]); SLOTS[l]=body["expended"]; return s.out(200,dict(character_id=MIRA,slot_level=l,expended=SLOTS[l]))
                if t in("/long-rest","/short-rest"):
                    if t=="/long-rest": c["current_hp"]=c["max_hp"]
                    return s.out(200,c)
            if t.startswith("/hit-dice"):
                used=HD.setdefault(c["id"],{})
                if s.command=="GET": return s.out(200,{"dice":[dict(die_size=d,expended=used.get(d,0)) for d in (6,8,10,12)]})
                d=int(t.split("/")[-1]); used[d]=body["expended"]; return s.out(200,dict(character_id=c["id"],die_size=d,expended=used[d]))
            if t in("/feats","/spells","/inventory","/spell-slots","/proficiencies","/weapon-masteries","/optional-features"): return s.out(200,[])
        s.out(404,{"error":"not here"})
    do_GET=do_POST=do_PUT=do_PATCH=do_DELETE=go
    def log_message(s,*a): pass
ThreadingHTTPServer(("0.0.0.0",int(sys.argv[1])),H).serve_forever()
