# FrostQoin server runner

The **FrostQoin deploy** workflow builds `qoin-node` and `icelynx` on GitHub's
own runner, then a self-hosted runner on the FrostQoin server installs them,
restarts `frost-qore` and checks the chain with IceLynx. The node keeps
listening on 127.0.0.1 only; nothing here opens a port.

Do the setup below once, signed in to the server with your own sudo user.
Copy `deploy/frost-qore.service` and `deploy/frost-qore-deploy` to the server
first, for example with `scp` from your own checkout.

## 1. A user for the runner

```sh
sudo adduser --disabled-password --gecos "" frostdeploy
```

## 2. The node service, starting at boot

The repo's unit has no install section, so add one when you copy it:

```sh
sudo install -m 644 frost-qore.service /etc/systemd/system/frost-qore.service
printf '\n[Install]\nWantedBy=multi-user.target\n' | sudo tee -a /etc/systemd/system/frost-qore.service
sudo systemctl daemon-reload
sudo systemctl enable frost-qore
```

The first deploy starts it.

## 3. The root helper and its one sudo rule

```sh
sudo install -o root -g root -m 755 frost-qore-deploy /usr/local/sbin/frost-qore-deploy
echo 'frostdeploy ALL=(root) NOPASSWD: /usr/local/sbin/frost-qore-deploy' | sudo tee /etc/sudoers.d/frostdeploy
sudo chmod 440 /etc/sudoers.d/frostdeploy
sudo visudo -c
```

The helper only swaps the two binaries, restarts the service, rolls back and
reports status. It never touches the unit file, so a workflow can't change who
the node runs as. If you change the helper in the repo, install it again by hand.

## 4. The GitHub runner

The runner belongs to the private Frostnote repo, never to frost-qore. frost-qore
is public, and a pull request on a public repo can change a workflow to run on
any runner registered there. Frostnote's FrostQoin deploy workflow checks out a
pinned frost-qore commit and deploys it.


1. In GitHub, open **Frostnote** (private), then Settings, Actions, Runners, New self-hosted
   runner, Linux, x64. Keep that page open; it shows the download commands and
   a one-time token.
2. On the server, `sudo -iu frostdeploy`, then run the page's download and
   extract commands in `~/actions-runner`.
3. Configure it with the token from that page:

   ```sh
   ./config.sh --url https://github.com/FrosTether/Frostnote --token TOKEN_FROM_THAT_PAGE \
     --name frostqoin-cloudzy --labels frostqoin-cloudzy --unattended
   exit
   ```

4. Run it as a service under `frostdeploy`:

   ```sh
   cd /home/frostdeploy/actions-runner
   sudo ./svc.sh install frostdeploy
   sudo ./svc.sh start
   ```

## 5. Use it

In **Frostnote**: Actions, FrostQoin deploy, Run workflow, enter the frost-qore
commit or branch to deploy (default `main`), then pick:

- **deploy:** build on GitHub, run the QOIN-RC test, install on the server,
  restart, and go back to the previous build by itself if the new one doesn't answer.
- **status:** service state plus an IceLynx check of the chain.
- **restart:** restart and check.
- **rollback:** put the previous build back.

Runs start from `main` only.
