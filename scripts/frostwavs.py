"""Independent OM.QLC audit. Usage: python3 frostwavs.py OM.QLC
Pass --stream to pipe a verified canonical WAV to a player on stdout.
Requires Python 3 and numpy. No node, wallet, or network access.
"""
import sys
import argparse
import struct
import zlib
from frostnote import H, pcm, params
import hashlib

EXPECTED = bytes.fromhex('a058a5804aa28ecacf61ddd1afbbc66aaaca1721de2dd817eb14c5425dc1c6a1')
SEED = H(b'QOIN/OM.WAV/v1/17')
HALVES = ['5ec4692ac2989ff63d35d2771693c3acec3369eaa43fb135bfb99b7c96fe9186',
          'ed98403edc79ffae7d52c338a2a14efd6cefe8b85fe16d645fcd0c276ddc9435']
HEADER = struct.pack('<4sI4s4sIHHIIHH4sI',b'RIFF',57600036,b'WAVE',b'fmt ',16,1,2,48000,192000,4,16,b'data',57600000)

def check(ok, label):
    if not ok:
        raise ValueError(label)
    print('PASS', label, file=sys.stderr)

def inspect(raw):
    check(len(raw)==49,'49-byte record')
    check(raw[:4]==b'QLC4','FrostSync version')
    check(raw[4:12]==bytes(8),'anchor index')
    check(raw[12:44]==SEED,'OM seed')
    check(raw[44]==6,'carrier index')
    check(zlib.crc32(raw[:45])==int.from_bytes(raw[45:],'little'),'CRC32')
    seed=raw[12:44]
    check(params(seed)[0]==(741000000000,745000000000),'initial stereo pair')
    full=hashlib.sha3_256(HEADER)
    sync=[hashlib.sha3_256(),hashlib.sha3_256()]
    size=0
    for half in range(2):
        part=hashlib.sha3_256()
        for n in range(150*half,150*(half+1)):
            b=pcm(seed,n)
            if n<4 or n>=296:
                sync[half].update(b)
            size+=len(b)
            full.update(b)
            part.update(b)
        check(part.hexdigest()==HALVES[half],['Mix','Master'][half])
    check(size==57600000,'300 seconds of stereo PCM')
    check(sync[0].digest()==sync[1].digest(),'matching four-second boundaries')
    check(full.digest()==EXPECTED,'canonical WAV SHA3-256')
    return seed

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('recipe')
    p.add_argument('--stream',action='store_true')
    a=p.parse_args()
    try:
        with open(a.recipe,'rb') as f:
            seed=inspect(f.read(50))
        if a.stream:
            if sys.stdout.isatty():
                p.error('Pipe --stream to a WAV player')
            sys.stdout.buffer.write(HEADER)
            for n in range(300):
                sys.stdout.buffer.write(pcm(seed,n))
    except (ValueError,OSError) as e:
        sys.exit(str(e))
