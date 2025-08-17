cross build --target x86_64-unknown-linux-gnu --release
tar -a -c -f riichitomy.zip bot.py -C target/x86_64-unknown-linux-gnu/release riichitomy
