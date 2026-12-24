"""Shared helpers. Needs ../.env and texts/{ja,zh,ko}.json: a list of paragraphs each.
The texts are not in the repository; use public-domain fiction."""
import json,os,urllib.request,time,re,threading
HERE=os.path.dirname(os.path.abspath(__file__))
for l in open(os.path.join(HERE,'..','.env')):
    k,v=l.strip().split('=',1); os.environ.setdefault(k,v)
use={}; lock=threading.Lock()
def chat(system,user,model='deepseek-v4.1-flash',think=False,js=False,mx=12000,tag=''):
    b=dict(model=model,messages=[dict(role='system',content=system),dict(role='user',content=user)],max_tokens=mx,thinking=dict(type='enabled' if think else 'disabled'))
    if think: b['reasoning_effort']='low'
    if js: b['response_format']=dict(type='json_object')
    for a in range(4):
        try:
            t=time.time()
            r=json.load(urllib.request.urlopen(urllib.request.Request(os.environ['IVEQ_BASE_URL']+'/chat/completions',json.dumps(b).encode(),{'Authorization':'Bearer '+os.environ['IVEQ_API_KEY'],'Content-Type':'application/json'}),timeout=100))
            with lock:
                u=use.setdefault(tag or model,[0,0,0,0.0]); u[0]+=1;u[1]+=r['usage']['prompt_tokens'];u[2]+=r['usage']['completion_tokens'];u[3]+=time.time()-t
            return r['choices'][0]['message']['content'],r['choices'][0]['finish_reason']
        except Exception as e:
            if a==3: return '','error '+type(e).__name__
            time.sleep(1.5*(a+1))
def chunks(ps,size):
    out=[];cur=[];n=0
    for p in ps:
        if cur and n+len(p[1])>size: out.append(cur);cur=[];n=0
        cur.append(p);n+=len(p[1])
    return out+[cur] if cur else out
def src(lang,limit):
    ps=json.load(open(os.path.join(HERE,'texts',lang+'.json')));out=[];n=0
    for i,p in enumerate(ps):
        if n>limit: break
        if i%3==1:                       # mark one whole clause in every third paragraph
            cl=[m for m in re.finditer(r'[^、。，「」“”‘’？！!?,.\s…—（）()︰；:;"\']{3,12}(?=[、。，？！!?,.；])',p)]
            if cl:
                m=cl[len(cl)//2]; p=p[:m.start()]+'<t1>'+m[0]+'</t1>'+p[m.end():]+('<t2/>' if i%2 else '')
        out.append((f'ch01_p{i+1:03}',p));n+=len(p)
    return out
