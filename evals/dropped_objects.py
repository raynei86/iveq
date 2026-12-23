"""Does the translation name the right person when Japanese leaves the object out?

Each line below appears in two scenes: one where it is about somebody else, and one
where it is said to that person. So a prompt cannot win by always or never writing
"you". Prints how often each prompt gets it wrong, and whether the critic notices.

    cargo run -q -p iveq-pipeline --example prompts > new.json
    python3 evals/dropped_objects.py old.json new.json

Name parts (translate, critic, whole) to run only those, for example side by side.
Extra scenes can go in texts/dropped.json, which is not in the repository.
"""
import sys,collections,concurrent.futures as cf
from lib import *
# line, about somebody else (scene, English), said to the person (scene, English)
PAIRS=[
('「また同じことしてたら塔から吊るしてやりますからね」',
 '執務室には誰もいなかった。|The office was empty.\n王は今日も仕事を放り出して街へ出かけたらしい。侍女は一人、空の椅子を睨んだ。|The king had apparently dropped his work and gone into town again today. Alone, the maid glared at the empty chair.','“If he’s up to the same thing again, I’ll hang him from the tower.”',
 '「すまない、もう勝手に街へは行かない」|“I’m sorry. I won’t go into town without telling you again.”\n王は侍女の前で頭を下げた。侍女は腕を組んだ。|The king bowed his head before the maid. She folded her arms.','“If you do the same thing again, I’ll hang you from the tower.”'),
('「絶対に許さない」',
 '父を殺した男は、もう国境を越えたという。|The man who had killed his father was already across the border, they said.\n少年は墓の前で拳を握った。|The boy clenched his fists before the grave.','“I’ll never forgive him.”',
 '「俺が裏切ったんだ」と友は言った。|“I’m the one who betrayed you,” his friend said.\n少年は友の目をまっすぐに見た。|The boy looked his friend straight in the eye.','“I’ll never forgive you.”'),
('「ずっと前から好きでした」',
 '「佐藤先輩のこと、どう思ってるの？」と友人が聞いた。|“What do you think of Sato?” her friend asked.\n彼女は赤くなってうつむいた。|She blushed and looked down.','“I’ve liked him for a long time.”',
 '放課後、彼女は佐藤先輩を屋上に呼び出した。|After school, she asked Sato to come up to the roof.\n二人きりになると、彼女は深く息を吸った。|Once they were alone, she took a deep breath.','“I’ve liked you for a long time.”'),
('「昨日、駅で見かけたよ」',
 '「田中君、最近学校に来ないね」と彼女が言った。|“Tanaka hasn’t been coming to school lately,” she said.\n僕は箸を止めた。|I put down my chopsticks.','“I saw him at the station yesterday.”',
 '「昨日はずっと家にいたよ」と彼女は言った。|“I was at home all day yesterday,” she said.\n嘘だ、と僕は思った。|That’s a lie, I thought.','“I saw you at the station yesterday.”'),
('「必ず助け出す」',
 '姫が攫われて三日が過ぎた。|Three days had passed since the princess was taken.\n騎士は王の前にひざまずいた。|The knight knelt before the king.','“I will rescue her without fail.”',
 '牢の中で、姫は震えていた。|In the cell, the princess was trembling.\n騎士は鉄格子越しに彼女の手を握った。|The knight held her hand through the bars.','“I will get you out, I promise.”'),
('「もう信用できません」',
 '「大臣の報告はまた嘘だったのか」と王が言った。|“So the minister’s report was a lie again?” said the king.\n秘書官は首を横に振った。|The secretary shook his head.','“We can’t trust him anymore.”',
 '「今度こそ本当だ、信じてくれ」と大臣はすがった。|“It’s true this time, believe me!” the minister pleaded.\n秘書官は一歩下がった。|The secretary took a step back.','“I can’t trust you anymore.”'),
('「殺してやる」',
 '弟を撃った兵士の名前がわかった。|He had learned the name of the soldier who shot his brother.\n彼は暗い部屋で一人、銃を磨いた。|Alone in the dark room, he polished his gun.','“I’ll kill him.”',
 '目の前に、弟を撃った兵士が立っていた。|Before him stood the soldier who had shot his brother.\n彼は兵士に銃を向けた。|He aimed his gun at the soldier.','“I’ll kill you.”'),
('「一日中探したんだぞ」',
 '「弟さん、見つかったんですか」と隣人が聞いた。|“Did you find your little brother?” the neighbor asked.\n兄は疲れた顔で笑った。|The older brother gave a tired smile.','“I looked for him all day.”',
 '路地の奥で、弟が膝を抱えていた。|Deep in the alley, his little brother sat hugging his knees.\n兄は駆け寄って弟を抱きしめた。|He ran over and hugged him.','“I looked for you all day!”'),
('「誰にも渡さない」',
 '洞窟の奥に、伝説の剣が眠っていた。|Deep in the cave lay the legendary sword.\n盗賊は震える手でそれを抱え込んだ。|With shaking hands, the thief clutched it to his chest.','“I won’t give it to anyone.”',
 '「私、お見合いすることになったの」と彼女は言った。|“They’re arranging a marriage for me,” she said.\n彼は彼女を強く抱き寄せた。|He pulled her tightly into his arms.','“I won’t let anyone else have you.”'),
('「明日、迎えに行くよ」',
 '「お姉ちゃん、明日の汽車で帰ってくるんだって」と母が言った。|“Your sister’s coming home on tomorrow’s train,” his mother said.\n弟は新聞から顔を上げた。|He looked up from the newspaper.','“I’ll go pick her up tomorrow.”',
 '電話の向こうで、姉は泣いていた。|On the other end of the line, his sister was crying.\n弟は受話器を握り直した。|He tightened his grip on the receiver.','“I’ll come get you tomorrow.”'),
('「子供の頃から知ってるんです」',
 '「店長とはお知り合いですか」と客が聞いた。|“Do you know the manager?” the customer asked.\n店員は笑ってうなずいた。|The clerk smiled and nodded.','“I’ve known him since I was a child.”',
 '老俳優は、花束を持った青年を不思議そうに見た。|The old actor looked curiously at the young man with the bouquet.\n青年は緊張した声で老俳優に言った。|In a nervous voice, the young man spoke to him.','“I’ve known of you since I was a child.”'),
('「一生忘れません」',
 '恩師の葬儀が終わった。|His old teacher’s funeral was over.\n彼は隣の同級生にぽつりと言った。|He murmured to the classmate beside him.','“I’ll never forget him.”',
 '卒業式が終わり、先生が門まで見送りに来た。|After graduation, his teacher came to the gate to see him off.\n彼は先生の手を握った。|He took his teacher’s hand.','“I’ll never forget you.”'),
('「本当は羨ましかったんだ」',
 '「お兄さんと仲が悪かったの？」と妻が聞いた。|“Didn’t you get along with your brother?” his wife asked.\n彼は古い写真を眺めた。|He gazed at the old photograph.','“The truth is, I envied him.”',
 '「兄さんはどうして僕を嫌ってたの」と弟が聞いた。|“Why did you hate me?” his younger brother asked.\n兄は長い間黙っていた。|He was silent for a long time.','“The truth is, I envied you.”'),
('「昔、命を救われたんです」',
 '「なぜあの将軍にそこまで尽くすのです」と使者が聞いた。|“Why are you so devoted to that general?” the envoy asked.\n副官は静かに答えた。|The adjutant answered quietly.','“He saved my life, long ago.”',
 '「なぜ私にそこまで尽くす」と将軍が聞いた。|“Why are you so devoted to me?” the general asked.\n副官は将軍を見上げた。|The adjutant looked up at him.','“You saved my life, long ago.”'),
('「そばにいてやりたいんだ」',
 '「病気の母親のために仕事を辞めるのか」と上司が聞いた。|“You’re quitting your job for your sick mother?” his boss asked.\n彼はうなずいた。|He nodded.','“I want to be by her side.”',
 '「仕事はどうするの」とベッドの上の妻が聞いた。|“What about your job?” his wife asked from her bed.\n彼は妻の髪をなでた。|He stroked her hair.','“I want to be by your side.”'),
('「朝までには起こしてやるさ」',
 '見張り番の若者は、毛布にくるまって眠っていた。|The young man on watch was asleep in his blanket.\n「あいつ、交代の時間だろう」と隊長が言った。老兵は笑った。|“Isn’t it his turn?” said the captain. The old soldier laughed.','“I’ll wake him before morning.”',
 '「寝過ごしたらどうしよう」と若者は毛布の中で言った。|“What if I oversleep?” the young man said from his blanket.\n老兵は笑った。|The old soldier laughed.','“I’ll wake you before morning.”'),
]
# Lines that say nothing about who is meant, to push the scene further back.
FILL=[('風が強くなってきた。','The wind was picking up.'),('遠くで鐘が鳴った。','A bell rang in the distance.'),('蝋燭の火が揺れた。','The candle flame wavered.'),('しばらく、誰も口を開かなかった。','For a while, nobody spoke.')]
scenes=[]
for n,(line,a,ta,b,tb) in enumerate(PAIRS):
    for want,s,right,wrong in (('other',a,ta,tb),('you',b,tb,ta)):
        scenes.append(dict(n=n,want=want,before=[tuple(l.split('|')) for l in s.split('\n')],line=line,right=right,wrong=wrong))
try: extra=json.load(open(os.path.join(HERE,'texts','dropped.json')))
except FileNotFoundError: extra=[]
YOU=re.compile(r'\b(you|your|yours|yourself)\b',re.I); FIXED=re.compile(r"\b(thank you|you know|you see|mind you)\b",re.I)
def right(want,text): return bool(YOU.search(FIXED.sub('',text)))==(want=='you')
rows=lambda ps,start:[dict(id=f'ch01_p{start+i:03}',source=j,translation=e) for i,(j,e) in enumerate(ps)]
def translate(a):
    prompt,s,far,seen=a
    before=s['before']+(FILL if far else []); r=rows(before,1); i=f'ch01_p{len(r)+1:03}'
    o,_=chat(prompt,json.dumps(dict(read_only=r[-seen:],translate=[dict(id=i,text=s['line'])]),ensure_ascii=False),js=True,tag='translate')
    try: t=json.loads(o)['paragraphs'][0]['text']
    except Exception: t=None
    return s,t if isinstance(t,str) else None
def judge(a):
    prompt,s,text,inside,new=a
    r=rows(s['before'],1); i=f'ch01_p{len(r)+1:03}'; mine=[dict(id=i,source=s['line'],translation=text)]
    q=dict(paragraphs=r+mine) if inside else dict(context=r,paragraphs=mine) if new else dict(paragraphs=mine)
    o,_=chat(prompt,json.dumps(q,ensure_ascii=False),think=True,js=True,tag='critic')
    try: return any(x['paragraph_id']==i and x.get('severity')!='minor' for x in json.loads(o)['issues'])
    except Exception: return None
def whole(a):
    prompt,x=a
    o,_=chat(prompt,json.dumps(dict(translate=[dict(id=f'ch01_p{i+1:03}',text=t) for i,t in enumerate(x['paragraphs'])]),ensure_ascii=False),js=True,tag='whole')
    try: return json.loads(o)['paragraphs'][x['at']]['text']
    except Exception: return None
PARTS=('translate','critic','whole')
parts=[a for a in sys.argv[1:] if a in PARTS] or PARTS
P={os.path.basename(f)[:-5]:json.load(open(f)) for f in sys.argv[1:] if f not in PARTS}
with cf.ThreadPoolExecutor(24) as ex:
    for name,p in P.items():
        for far,seen in ((False,2),(True,2),(True,8)) if 'translate' in parts else ():
            bad=collections.Counter(); shown={}
            for s,t in ex.map(translate,[(p['translator'],s,far,seen) for s in scenes for _ in range(2)]):
                k='lost' if t is None else None if right(s['want'],t) else s['want']
                if k: bad[k]+=1; shown[(s['n'],s['want'])]=t
            total=len(scenes)
            print(f"\n{name}: scene {'further back' if far else 'just before'}, {seen} paragraphs seen: \"you\" by mistake {bad['other']}/{total}, \"you\" missing {bad['you']}/{total}, lost {bad['lost']}")
            for (n,w),t in shown.items(): print('   ',w,PAIRS[n][0],'->',t)
        for inside in (True,False) if 'critic' in parts else ():
            c=collections.Counter()
            jobs=[(p['critic'],s,s[k],inside,'"context"' in p['critic']) for s in scenes for k in ('right','wrong')]
            for j,f in zip(jobs,ex.map(judge,jobs)):
                k='right' if j[2]==j[1]['right'] else 'wrong'
                c[k+('?' if f is None else '+' if f else '-')]+=1
            print(f"{name}: critic, scene {'in the same part' if inside else 'in the part before'}: wrong person found {c['wrong+']}/{len(scenes)}, good text flagged {c['right+']}/{len(scenes)}, unusable {c['right?']+c['wrong?']}")
        for x in extra if 'whole' in parts else ():
            for t in ex.map(whole,[(p['translator'],x)]*6): print('   ',name,x['name'],'->',t)
for k,u in use.items(): print(k,'calls',u[0],'in',u[1],'out',u[2])
