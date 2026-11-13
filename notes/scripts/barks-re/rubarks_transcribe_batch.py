"""Batched version of rubarks_transcribe.py (every bark clip is < 30 s, so one padded mel window each).
usage: python rubarks_transcribe_batch.py outdir [wavdir]  -- resumes outdir/transcripts.json"""
import sys, json, torch, whisper
from pathlib import Path
out = Path(sys.argv[1]); wavdir = Path(sys.argv[2]) if len(sys.argv) > 2 and not sys.argv[2].startswith('--') else out
idx = json.loads((out / 'index.json').read_text())
tp = out / 'transcripts.json'
res = json.loads(tp.read_text(encoding='utf-8')) if tp.exists() else {}
todo = [r for r in idx if r.get('wav') and r['file'] not in res]
print(len(todo), 'to do', flush=True)
B = 16
def run(model, recs):
    mels = []
    for r in recs:
        a = whisper.pad_or_trim(whisper.load_audio(str((wavdir / Path(r['wav']).name).resolve())))
        mels.append(whisper.log_mel_spectrogram(a, n_mels=model.dims.n_mels))
    mel = torch.stack(mels).to(model.device)
    opts = whisper.DecodingOptions(language='en', without_timestamps=True, fp16=True)
    return [x.text.strip() for x in whisper.decode(model, mel, opts)]
turbo = whisper.load_model('large-v3-turbo')
med = whisper.load_model('medium') if '--med' in sys.argv else None
for i in range(0, len(todo), B):
    recs = todo[i:i + B]
    t1 = run(turbo, recs); t2 = run(med, recs) if med else [''] * len(recs)
    for r, a, b in zip(recs, t1, t2):
        res[r['file']] = dict(state=r['state'], person=r['person'], lang='en', text=a, med=b)
    tp.write_text(json.dumps(res, indent=1, ensure_ascii=False), encoding='utf-8')
    print(i + len(recs), recs[-1]['file'], '|', t1[-1], '|', t2[-1], flush=True)
print('DONE')
