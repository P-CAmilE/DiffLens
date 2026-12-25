"""Check the Windows shell icon and application manifest without running the PE."""
from pathlib import Path
from struct import unpack_from
import sys
import xml.etree.ElementTree as ET

exe = Path(sys.argv[1]).read_bytes()
ico = (Path(__file__).resolve().parents[1] / 'assets/icon.ico').read_bytes()
pe, = unpack_from('<I', exe, 60)
sections, optional_size = unpack_from('<H12xH', exe, pe + 6)
for index in range(sections):
    pos = pe + 24 + optional_size + 40 * index
    if exe[pos:pos + 8] == b'.rsrc\0\0\0':
        rva, size, start = unpack_from('<III', exe, pos + 12)
        resources = exe[start:start + size]
        break
else:
    sys.exit('Missing PE resource section')


def directory(offset):
    named, ids = unpack_from('<HH', resources, offset + 12)
    return dict(unpack_from('<II', resources, offset + 16 + i * 8)
                for i in range(named, named + ids))


def resource(kind, key):
    types = directory(0)
    items = directory(types[kind] & 0x7fffffff)
    languages = directory(items[key] & 0x7fffffff)
    data, length = unpack_from('<II', resources, next(iter(languages.values())))
    return resources[data - rva:data - rva + length]


group = resource(14, 1)  # RT_GROUP_ICON
count, = unpack_from('<H', ico, 4)
if not count or group[:6] != ico[:6]:
    sys.exit('Incorrect Windows icon group')
sizes = []
for i in range(count):
    src = 6 + 16 * i
    dst = 6 + 14 * i
    length, offset = unpack_from('<II', ico, src + 8)
    key, = unpack_from('<H', group, dst + 12)
    if (group[dst:dst + 12] != ico[src:src + 12]
            or resource(3, key) != ico[offset:offset + length]):  # RT_ICON
        sys.exit(f'Windows icon frame {i} does not match assets/icon.ico')
    sizes.append(ico[src] or 256)
print('Verified embedded Windows icon sizes (px):', *sizes)

if 24 not in directory(0):
    sys.exit('Missing Windows application manifest')
manifest = ET.fromstring(resource(24, 1))  # RT_MANIFEST, CREATEPROCESS_MANIFEST_RESOURCE_ID
ns = {'asm': 'urn:schemas-microsoft-com:asm.v3',
      'ws': 'http://schemas.microsoft.com/SMI/2020/WindowsSettings'}
if manifest.findtext('asm:application/asm:windowsSettings/ws:heapType', namespaces=ns) != 'SegmentHeap':
    sys.exit('Missing SegmentHeap setting in the Windows application manifest')
print('Verified Windows SegmentHeap manifest')
