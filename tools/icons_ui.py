from pathlib import Path
import json,re
icons={}
for i in 'search library book-open book-open-text history star heart bookmark files file-text file-pen-line folder-open sun moon settings-2 settings minus plus x square chevron-left chevron-right arrow-left arrow-right panel-left columns-2 columns-3 scan-text text-cursor-input type save copy check layers list layout-grid ellipsis trash-2 maximize minimize rotate-ccw chevron-down scroll-text notebook-pen file-code-2 circle-help clock-3 house pencil icons panel-right sliders-horizontal rows-3 book book-marked monitor cog text-align-start align-left read-text zoom-in highlighter contrast eye square-pen check-check external-link underline strikethrough circle undo-2 redo-2 bold italic mouse-pointer-2 pen-line'.split():
    p=Path('.work/node_modules/lucide-static/icons')/(i+'.svg')
    if p.exists(): icons[i]=p.read_text().split('>\n',2)[-1].split('</svg>')[0].strip()
    else: print(i)
Path('ui/icons.js').write_text('const icons='+json.dumps(icons)+';')

