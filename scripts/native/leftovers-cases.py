# Cases added to leftovers-ab.py (exec'd inside it).
CASES['help-results'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--run', 'help.contents'], live='pause 3\ntype pen\npause 2\nmove 5 5\npause 1\n', crop=(300, 40, 1100, 860), themes=('dark', 'light'),
    esteps=[{'eval': "__frameling.overlays.openHelp(undefined, undefined, 'pen'); true"}, {'wait': 1200}, {'move': [700, 5]}, {'wait': 300}])
CASES['layers-rows'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--run', 'view.panel.layers'], crop=(1000, 40, 1400, 700), themes=('dark', 'light'),
    esteps=[RUN('view.panel.layers'), {'wait': 1000}, {'move': [700, 5]}, {'wait': 300}])
CASES['history-rows'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--run', 'view.panel.history'], crop=(1000, 40, 1400, 500), themes=('dark',),
    esteps=[RUN('view.panel.history'), {'wait': 1000}, {'move': [700, 5]}, {'wait': 300}])
CASES['artboards-rows'] = dict(file=HERO, flags=['--run', 'view.panel.artboards'], crop=(1000, 40, 1400, 500), themes=('dark',),
    esteps=[RUN('view.panel.artboards'), {'wait': 1000}, {'move': [700, 5]}, {'wait': 300}])
CASES['palette-rows'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--run', 'palette.open'], live='pause 3\nkey ctrl+k\npause 1\ntype pen\npause 2\nmove 5 5\npause 1\n', crop=(300, 40, 1100, 700), themes=('dark',),
    esteps=[{'key': 'k', 'modifiers': ['control']}, {'wait': 600}, {'eval': "1"}, {'wait': 300}])
CASES['pen-offer'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--show', 'pencheck:offer'], crop=(230, 160, 1170, 700), themes=('dark', 'light'),
    esteps=[{'eval': "__frameling.overlays.state.set((o) => ({ ...o, penCheck: 'offer' })); true"}, {'wait': 1200}, {'move': [700, 5]}, {'wait': 300}])
CASES['pen-eraser-help'] = dict(doc='bouncing-ball', template='bouncing-ball', flags=['--show', 'pencheck:eraser'], crop=(230, 40, 1170, 880), themes=('dark', 'light'), electron=False)
for _k in ('history-rows', 'artboards-rows'):
    CASES[_k]['themes'] = ('dark', 'light')
