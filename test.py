import mjai

submissions = [
    "mjai.app/examples/shanten.zip",
    "mjai.app/examples/tsumogiri.zip",
    "mjai.app/examples/tsumogiri.zip",
    "riichitomy.zip",
]
mjai.Simulator(submissions, logs_dir="./logs", timeout=3.0).run()
