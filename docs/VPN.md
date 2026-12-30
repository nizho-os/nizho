# Company VPNs: which kinds can be set up

Read from the list of packages in a test build of 27 December 2026. "Can be set up" means that the parts are in
the image. It does not mean that it connects to your company: no kind has been tried with a company's or a
provider's server.

A VPN is added in System Settings, on the page "Wi-Fi & Networking", under the heading "Wi-Fi & Internet". Ask your
company which kind it uses.

| Kind | On Nizho | Tried |
|---|---|---|
| WireGuard | Can be set up | In a virtual machine, not with a real server |
| OpenVPN | Can be set up | No |
| Cisco AnyConnect and compatible | Can be set up (OpenConnect) | No |
| GlobalProtect, Pulse or Ivanti, Fortinet, F5, Juniper, Array | Can be set up (OpenConnect) | No |
| Older Cisco IPsec with a group name and password | Can be set up (vpnc) | No |
| IPsec, including IKEv2 | Can be set up (Libreswan). See the note on names below | No |
| PPTP, an old kind | Can be set up | No |
| L2TP, with or without IPsec | Cannot be expected to connect: the settings offer it, but a part of the kernel it needs is not in the image | No |
| SSTP | Needs a package that is not in the image | No |
| IKEv2 through strongSwan | Needs a package that is not in the image | No |

Nizho has no button that adds a package to the system.

## Company names with PPTP and IPsec

Internal names, such as a company web page that only works in the office, are looked up by a DNS server the VPN
brings. With PPTP and with IPsec that makes no network device of its own, Nizho does not recognise the VPN for
this: names can go to Quad9, and internal names can then fail. This is read from the code and has not been tried.
Details: [THREAT-MODEL.md](THREAT-MODEL.md), "DNS with a VPN".
