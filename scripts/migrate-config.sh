#!/bin/sh
# ZenCopy: move a configuration written by an earlier version to the shape
# this version reads. For macOS and Linux; Windows has migrate-config.ps1.
#
# Run it once, with ZenCopy not running:
#
#   sh migrate-config.sh
#
# Update ZenCopy first. The script works before the update as well, but a
# version before this one does not read what it writes, and makes a
# rules.json of its own again once a rule is changed there.
#
# It covers every version that left a `version` file in the configuration
# folder (0.14.0 and later; a folder without one is not touched). Between
# those versions and this one, five things changed, and they are all this
# script moves:
#
#   - rules.json is gone. Its rules ("overrides") are the folder's own now,
#     in prompts/zencopy.json, and what each kind of copy runs is a setting
#     (kindPrompts in settings.json).
#   - A prompt is known by its file's name. A file that states another id in
#     its frontmatter is meant by its name wherever it was meant by that id.
#   - The pre-installed prompt "Auto" (0.14.0) is gone. A kind of copy that
#     ran it runs that kind's default, a rule that ran it is left out, and
#     its quick slot goes to a pre-installed prompt that has none. The same
#     is done for any prompt that is no longer there.
#   - A rule names a prompt's file with its .md (mail/reply.md), where 0.19.0
#     wrote the name without it: the rules of prompts/zencopy.json are
#     renamed, and the ones you turned off with them. The rules of any other
#     prompt folder - one you added, one inside your own - are that folder's
#     file's to change: add the .md there, or choose the rule's prompt again
#     in the settings window.
#   - What you say of yourself ("About you") is a file of its own, user-context.md
#     beside settings.json, where settings.json kept it (userContext): the
#     text is moved there. Where that file is there already, settings.json
#     is left as it is.
#
# rules.json is deleted once what it says has been moved, and nothing is kept
# of the files as they were. What is written is JSON as ZenCopy writes it:
# two spaces a level, and line feeds. A second run finds nothing to do.

set -eu

case "$(uname -s)" in
  Darwin)
    config="$HOME/Library/Application Support/app.zencopy"
    data="$config"
    ;;
  Linux)
    config="${XDG_CONFIG_HOME:-$HOME/.config}/app.zencopy"
    data="${XDG_DATA_HOME:-$HOME/.local/share}/app.zencopy"
    ;;
  *)
    echo "ZenCopy: this script is for macOS and Linux (Windows has migrate-config.ps1)." >&2
    exit 1
    ;;
esac

if [ ! -f "$config/version" ]; then
  echo "ZenCopy: no version file in $config, so this is no configuration this script can migrate." >&2
  echo "Nothing was changed." >&2
  exit 1
fi

if pgrep -x zencopy >/dev/null 2>&1 || pgrep -x ZenCopy >/dev/null 2>&1; then
  echo "ZenCopy is running. Quit it from its tray menu, then run this again." >&2
  echo "Nothing was changed." >&2
  exit 1
fi

if ! perl -MJSON::PP -e 1 >/dev/null 2>&1; then
  echo "ZenCopy: this script needs perl with its JSON::PP module, which was not found." >&2
  echo "Nothing was changed." >&2
  exit 1
fi

exec perl - "$config" "$data" <<'PERL'
use strict;
use warnings;
use Encode qw(decode encode);
use JSON::PP;

my ($config, $data) = @ARGV;
my $json = JSON::PP->new->utf8->canonical->indent->space_after->indent_length(2);
# The pre-installed prompts of this version, in the order of the quick slots.
my @builtins = qw(zencopy-summarize zencopy-explain zencopy-translate zencopy-polish zencopy-custom);
my @kinds = qw(text image files);

sub stop {
    print STDERR "ZenCopy: $_[0]\nNothing was changed.\n";
    exit 1;
}

# What a file holds, without a byte-order mark; nothing for no file.
sub text_of {
    my ($path) = @_;
    open(my $in, '<:raw', $path) or return;
    local $/;
    my $text = <$in>;
    close $in;
    $text =~ s/^\xEF\xBB\xBF//;
    return $text;
}

# The JSON object a file holds: 'none' for no file or an empty one, 'bad' for
# one that is no JSON object.
sub object_in {
    my ($path) = @_;
    my $text = text_of($path);
    return 'none' if !defined $text || $text !~ /\S/;
    my $value = eval { $json->decode($text) };
    return ref $value eq 'HASH' ? ('ok', $value) : 'bad';
}

# The id a prompt file states in its frontmatter, if it states one.
sub stated_id {
    my ($path) = @_;
    my $text = text_of($path);
    return if !defined $text;
    $text =~ s/^[\r\n ]+//;
    my @lines = split /\r?\n/, $text;
    return if !@lines || $lines[0] !~ /^---\s*$/;
    shift @lines;
    for my $line (@lines) {
        last if $line =~ /^---\s*$/;
        next if $line !~ /^id:\s*(.*?)\s*$/;
        my $id = decode('UTF-8', $1);
        $id =~ s/^(['"])(.*)\1$/$2/;
        return length $id ? $id : undef;
    }
    return;
}

# What a rule calls a prompt: a file of its folder by the file's name there,
# .md and all, and a pre-installed prompt - a name of one part under their
# prefix - by its id. 0.19.0 wrote a file's name without its .md.
sub rule_name {
    my ($name) = @_;
    return $name =~ m{\Azencopy-[^/]*\z} || $name =~ /\.md\z/ ? $name : "$name.md";
}

# Have every rule of a list call its prompt that way; how many did not.
sub rename_in {
    my ($rules) = @_;
    my $renamed = 0;
    for my $rule (grep { ref eq 'HASH' && defined $_->{prompt} && !ref $_->{prompt} } @$rules) {
        my $name = rule_name($rule->{prompt});
        next if $name eq $rule->{prompt};
        $rule->{prompt} = $name;
        $renamed++;
    }
    return $renamed;
}

sub write_file {
    my ($path, $text) = @_;
    open(my $out, '>:raw', $path) or die "ZenCopy: cannot write $path ($!)\n";
    print $out $text;
    close $out or die "ZenCopy: cannot write $path ($!)\n";
}

my $rules_file = "$config/rules.json";
my $folder_file = "$config/prompts/zencopy.json";
my $settings_file = "$data/settings.json";
my $context_file = "$data/user-context.md";

# What every prompt that is there was known by, and what it is known by now:
# its file's name. The earlier versions read the files in the order of their
# names, and of two that stated one id the first counted. A file's name
# stands for the file as well, where it is nobody's id: that is what this
# version writes, and what a second run of this script finds.
my %name_of = map { $_ => $_ } @builtins;
if (opendir(my $dir, "$config/prompts")) {
    my @names = map { decode('UTF-8', s/\.md\z//r) } sort grep { /\.md\z/ } readdir $dir;
    closedir $dir;
    for my $name (@names) {
        my $id = stated_id("$config/prompts/" . encode('UTF-8', $name) . ".md") // $name;
        # An id under the pre-installed prompts' prefix was never read.
        $name_of{$id} //= $name if $id !~ /^zencopy-/;
    }
    for my $name (@names) {
        $name_of{$name} //= $name if $name !~ /^(?:zencopy-|\.)/;
    }
}

my $rules_there = -e $rules_file;
my ($rules_state, $rules) = object_in($rules_file);
my ($folder_state, $folder) = object_in($folder_file);
my ($settings_state, $settings) = object_in($settings_file);
stop("prompts/zencopy.json is no JSON object. Mend it or remove it, then run this again.")
    if $folder_state eq 'bad';
stop("settings.json is no JSON object. Mend it or remove it, then run this again.")
    if $settings_state eq 'bad';
$folder //= {};
$settings //= {};
stop('"rules" in prompts/zencopy.json is no list. Mend it, then run this again.')
    if exists $folder->{rules} && ref $folder->{rules} ne 'ARRAY';

# The rules, and what each kind of copy runs. A file that could not be read
# was not in use: the earlier versions ran their defaults then.
my (@moved, @left_out, %choice);
if ($rules_state eq 'ok') {
    my $overrides = ref $rules->{overrides} eq 'ARRAY' ? $rules->{overrides} : [];
    for my $rule (@$overrides) {
        if (ref $rule eq 'HASH' && defined $rule->{prompt} && !ref $rule->{prompt}) {
            my $name = $name_of{ $rule->{prompt} };
            if (!defined $name) {
                push @left_out, $rule->{prompt};
                next;
            }
            $rule->{prompt} = rule_name($name);
        }
        push @moved, $rule;
    }
    for my $kind (@kinds) {
        my $id = $rules->{$kind};
        if (defined $id && !ref $id) {
            # A prompt that is not there any more: the kind's default.
            $choice{$kind} = $name_of{$id} if defined $name_of{$id};
        } else {
            # No prompt was named for the kind: it ran nothing.
            $choice{$kind} = undef;
        }
    }
}

# The rules that are there already: 0.19.0's, which name a file without its
# .md - and the ones you turned off, which the settings keep as the rules say
# them, whichever folder's they are.
my $renamed = rename_in($folder->{rules} // []);
my $off_renamed = ref $settings->{rulesOff} eq 'ARRAY' ? rename_in($settings->{rulesOff}) : 0;

my $folder_changed = @moved > 0 || $renamed > 0;
$folder->{rules} = [ @{ $folder->{rules} // [] }, @moved ] if @moved;

# A kind of copy the settings already say something of keeps that.
my $kinds_changed = 0;
my $choices = ref $settings->{kindPrompts} eq 'HASH' ? $settings->{kindPrompts} : {};
for my $kind (grep { exists $choice{$_} && !exists $choices->{$_} } @kinds) {
    $choices->{$kind} = $choice{$kind};
    $kinds_changed = 1;
}
$settings->{kindPrompts} = $choices if $kinds_changed;

# The quick slots: one prompt for each. A slot whose prompt is not there goes
# to the first pre-installed prompt that is in no slot. A prompt this script
# cannot see - one in a subfolder, or in a folder you added, which 0.19.0
# knows by a path - keeps its slot.
my $slots = $settings->{quickPrompts};
if (ref $slots eq 'ARRAY' && @$slots == @builtins && !grep { !defined || ref } @$slots) {
    my @now = map { $name_of{$_} // (m{/} ? $_ : undef) } @$slots;
    for my $slot (@now) {
        next if defined $slot;
        ($slot) = grep { my $free = $_; !grep { defined && $_ eq $free } @now } @builtins;
    }
    if (join("\n", @now) ne join("\n", @$slots)) {
        $settings->{quickPrompts} = \@now;
        $kinds_changed = 1;
    }
}

# What you say of yourself: a file of its own now, with line feeds and one to
# end it. Where the file is there already, the settings keep what they say.
my $context;
my $context_dropped = 0;
if (defined $settings->{userContext} && !ref $settings->{userContext}) {
    my $text = $settings->{userContext} =~ s/\r\n?/\n/gr =~ s/\A[ \t\n]+|[ \t\n]+\z//gr;
    if (!length $text || !-e $context_file) {
        $context = $text if length $text;
        delete $settings->{userContext};
        $context_dropped = 1;
    }
}
my $settings_changed = $kinds_changed || $off_renamed > 0 || $context_dropped;

if (!$rules_there && !$folder_changed && !$settings_changed) {
    print "ZenCopy: nothing to migrate. This configuration is in the current shape.\n";
    exit 0;
}

if ($folder_changed) {
    mkdir "$config/prompts" if !-d "$config/prompts";
    write_file($folder_file, $json->encode($folder));
}
if ($settings_changed) {
    mkdir $data if !-d $data;
    write_file($context_file, encode('UTF-8', "$context\n")) if defined $context;
    write_file($settings_file, $json->encode($settings));
}
if ($rules_there) {
    unlink $rules_file or die "ZenCopy: cannot delete $rules_file ($!)\n";
}

print "ZenCopy: migrated.\n";
printf "  %d rule(s) moved from rules.json to prompts/zencopy.json\n", scalar @moved if $rules_state eq 'ok';
print "  rules.json did not read as rules, so it was not in use: deleted\n"
    if $rules_there && $rules_state ne 'ok';
printf "  %d rule(s) of prompts/zencopy.json now name their prompt's file with its .md\n", $renamed
    if $renamed;
printf "  %d rule(s) you turned off: renamed the same way\n", $off_renamed if $off_renamed;
print '  a rule that ran "', encode('UTF-8', $_), "\" was left out: that prompt is not there\n" for @left_out;
print "  what each kind of copy runs, and the quick slots: now in settings.json\n" if $kinds_changed;
print "  what you say of yourself (About you): now in user-context.md, beside settings.json\n" if defined $context;
PERL
